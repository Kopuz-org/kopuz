using System.Diagnostics;
using Google.Protobuf;
using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Storage;

namespace Kopuz;

/// <summary>What opening a detail page shows.</summary>
public abstract record Detail
{
    public sealed record Album(string Id, AlbumInfo? Info = null) : Detail;
    public sealed record Playlist(string Id) : Detail;
    public sealed record Genre(string Name) : Detail;
    public sealed record Catalog(CatalogItemKind Kind, string Id, string Title) : Detail;
}

/// <summary>The commands a track, album, artist or playlist offers, each built once for every menu that shows it.</summary>
internal static partial class Actions
{
    public static MenuFlyoutItem Add(MenuFlyout menu, string label, string glyph, Action action)
    {
        var item = new MenuFlyoutItem { Text = WireText.T(label), Icon = new FontIcon { Glyph = glyph } };
        item.Click += (_, _) => action();
        menu.Items.Add(item);
        return item;
    }

    public static void Separate(MenuFlyout menu)
    {
        if (menu.Items.Count > 0 && menu.Items[^1] is not MenuFlyoutSeparator) menu.Items.Add(new MenuFlyoutSeparator());
    }

    public static void Show(MenuFlyout menu, FrameworkElement anchor, Windows.Foundation.Point? at = null)
    {
        if (menu.Items.Count == 0) return;
        UiText.Apply(menu);
        if (at is { } point) menu.ShowAt(anchor, point);
        else menu.ShowAt(anchor);
    }

    internal static bool TryCopyText(string text)
    {
        try
        {
            var package = new Windows.ApplicationModel.DataTransfer.DataPackage();
            package.SetText(text);
            Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(package);
            return true;
        }
        catch (Exception error) when (error is System.Runtime.InteropServices.COMException or UnauthorizedAccessException)
        {
            Session.Notify("Couldn't copy to the clipboard.", InfoBarSeverity.Warning);
            return false;
        }
    }

    private static void RevealInExplorer(string path)
    {
        try
        {
            Process.Start(new ProcessStartInfo("explorer.exe", $"/select,\"{path}\"") { UseShellExecute = true });
        }
        catch (Exception error)
        {
            Session.Notify(error.Message, InfoBarSeverity.Warning);
        }
    }

    private static bool IsLocalFile(TrackInfo track) =>
        track.Uid.Length > 2 && Path.IsPathRooted(track.Uid) && File.Exists(track.Uid);

    public static MenuFlyout TrackMenu(TrackItem item)
    {
        var track = item.Track;
        var menu = new MenuFlyout();
        if (!Session.Daemon.Connected) return menu;
        var single = new QueueContext { Tracks = new QueueContext.Types.TrackKeys { Keys = { track.Key } } };
        Add(menu, "Play", "\uE768", () => item.Owner.Play(item));
        Add(menu, "Play next", "\uE893", () => Session.Daemon.ChangeQueue(single, QueueMode.PlayNext));
        Add(menu, "Add to queue", "\uE710", () => Session.Daemon.ChangeQueue(single, QueueMode.Append));
        Extras.AddJamItems(menu, [track.Key]);
        Separate(menu);
        if (Session.FavoritesKnown)
        {
            var favorite = Session.IsFavorite(track.Key);
            Add(menu, favorite ? "Remove from favorites" : "Add to favorites", favorite ? "\uEB52" : "\uEB51",
                () => Session.SetFavorite(track.Key, !favorite));
        }
        if (Session.CanEditPlaylists) AddPlaylistSubmenu(menu, [track]);
        if (Session.Capabilities.TrackRadio)
            Add(menu, "Start track radio", "\uE93E", () => Session.Daemon.Play(new QueueContext
            {
                TrackRadio = new QueueContext.Types.Key { Key_ = track.Key },
            }));
        Separate(menu);
        if (track.AlbumId.Length > 0)
            Add(menu, "Go to album", "\uE93C", () => Session.Navigate(typeof(Pages.DetailPage), new Detail.Album(track.AlbumId)));
        AddArtistItems(menu, track, closeNowPlaying: false);
        Separate(menu);
        if (Session.Capabilities.Downloads)
            Add(menu, track.Offline ? "Remove download" : "Download", track.Offline ? "\uE74D" : "\uE896", () => _ = ChangeDownloadAsync(track));
        if (Session.Capabilities.EditTags && track.Kind == TrackKind.Normal)
            Add(menu, "Edit info…", "\uE70F", () => _ = EditMetadataAsync(track));
        Add(menu, "Song info", "\uE946", () => _ = ShowInfoAsync(track));
        if (IsLocalFile(track))
            Add(menu, "Reveal in Explorer", "\uE838", () => RevealInExplorer(track.Uid));
        Add(menu, "Copy track info", "\uE8C8", () =>
        {
            if (TryCopyText(string.IsNullOrWhiteSpace(track.Artist) ? track.Title : $"{track.Artist} - {track.Title}"))
                Session.Notify("Copied", InfoBarSeverity.Success);
        });
        Add(menu, "Share", "\uE72D", () => _ = ShareAsync(track));
        AddRating(menu, track.Key);
        if (Session.Capabilities.Rate)
        {
            Add(menu, "Like", "\uE8E1", () => _ = RateAsync(track.Key, Rating.Like));
            Add(menu, "Dislike", "\uE8E0", () => _ = RateAsync(track.Key, Rating.Dislike));
        }
        if (Session.Capabilities.DeleteFromDisk)
        {
            Separate(menu);
            Add(menu, "Delete", "\uE74D", () => _ = DeleteTracksAsync([track]));
        }
        item.Owner.ExtraActions?.Invoke(menu, item);
        if (menu.Items.Count > 0 && menu.Items[^1] is MenuFlyoutSeparator) menu.Items.RemoveAt(menu.Items.Count - 1);
        return menu;
    }

    /// <summary>The playing song's menu, shared by the player bar and the full-screen player.</summary>
    public static void PlayingMenu(MenuFlyout menu)
    {
        menu.Items.Clear();
        if (Session.Daemon.Track is not { } track) return;
        if (Session.FavoritesKnown)
        {
            var favorite = Session.IsFavorite(track.Key);
            Add(menu, favorite ? "Remove from favorites" : "Add to favorites", favorite ? "\uEB52" : "\uEB51",
                () => Session.SetFavorite(track.Key, !favorite));
        }
        if (Session.CanEditPlaylists) AddPlaylistSubmenu(menu, [track]);
        Extras.AddJamItems(menu, [track.Key]);
        if (Session.Capabilities.TrackRadio)
            Add(menu, "Start track radio", "\uE93E", () => Session.Daemon.Play(new QueueContext { TrackRadio = new QueueContext.Types.Key { Key_ = track.Key } }));
        if (Session.Capabilities.DontRecommend && !Session.IsFavorite(track.Key))
            Add(menu, "Don't recommend", "\uE8E0", () => _ = DontRecommendAsync(track));
        Separate(menu);
        if (track.AlbumId.Length > 0)
            Add(menu, "Go to album", "\uE93C", () =>
            {
                Session.Window.ShowNowPlaying(false);
                Session.Navigate(typeof(Pages.DetailPage), new Detail.Album(track.AlbumId));
            });
        AddArtistItems(menu, track, closeNowPlaying: true);
        Separate(menu);
        if (Session.Capabilities.Downloads)
            Add(menu, track.Offline ? "Remove download" : "Download", track.Offline ? "\uE74D" : "\uE896", () => _ = ChangeDownloadAsync(track));
        if (Session.Capabilities.EditTags && track.Kind == TrackKind.Normal)
            Add(menu, "Edit info…", "\uE70F", () => _ = EditMetadataAsync(track));
        if (IsLocalFile(track))
            Add(menu, "Reveal in Explorer", "\uE838", () => RevealInExplorer(track.Uid));
        Add(menu, "Copy track info", "\uE8C8", () =>
        {
            if (TryCopyText(string.IsNullOrWhiteSpace(track.Artist) ? track.Title : $"{track.Artist} - {track.Title}"))
                Session.Notify("Copied", InfoBarSeverity.Success);
        });
        Add(menu, "Share", "\uE72D", () => _ = ShareAsync(track));
        Add(menu, "Song info", "\uE946", () => _ = ShowInfoAsync(track));
        AddRating(menu, track.Key);
        if (Session.Capabilities.Rate)
        {
            Add(menu, "Like", "\uE8E1", () => _ = RateAsync(track.Key, Rating.Like));
            Add(menu, "Dislike", "\uE8E0", () => _ = RateAsync(track.Key, Rating.Dislike));
        }
        Separate(menu);
        AddSpeed(menu);
        AddSleepTimer(menu);
    }

    private static void AddArtistItems(MenuFlyout menu, TrackInfo track, bool closeNowPlaying)
    {
        var seen = new HashSet<string>(StringComparer.Ordinal);
        var credits = new List<ArtistCredit>();
        foreach (var entry in track.Credits)
        {
            if (entry.HasKey && !string.IsNullOrWhiteSpace(entry.Key) && seen.Add(entry.Key))
                credits.Add(entry);
        }
        if (credits.Count == 0) return;
        if (credits.Count == 1)
        {
            var credit = credits[0];
            Add(menu, "Go to artist", "\uE77B", () =>
            {
                if (closeNowPlaying) Session.Window.ShowNowPlaying(false);
                Session.Navigate(typeof(Pages.ArtistPage), new ArtistInfo { Key = credit.Key, Name = credit.Name });
            });
            return;
        }
        var sub = new MenuFlyoutSubItem
        {
            Text = WireText.T("Go to artist"),
            Icon = new FontIcon { Glyph = "\uE77B" },
        };
        foreach (var entry in credits)
        {
            var credit = entry;
            var item = new MenuFlyoutItem { Text = credit.Name, Tag = "data" };
            item.Click += (_, _) =>
            {
                if (closeNowPlaying) Session.Window.ShowNowPlaying(false);
                Session.Navigate(typeof(Pages.ArtistPage), new ArtistInfo { Key = credit.Key, Name = credit.Name });
            };
            sub.Items.Add(item);
        }
        menu.Items.Add(sub);
    }

    public static MenuFlyout SelectionMenu(IReadOnlyList<TrackItem> items)
    {
        var menu = new MenuFlyout();
        if (items.Count == 0 || !Session.Daemon.Connected) return menu;
        var tracks = items.Select(item => item.Track).ToArray();
        var keys = items[0].Owner.Keys(items);
        Add(menu, "Play", "\uE768", () => Session.Daemon.Play(new QueueContext { Tracks = keys }));
        Add(menu, "Play next", "\uE893", () => Session.Daemon.ChangeQueue(new QueueContext { Tracks = keys }, QueueMode.PlayNext));
        Add(menu, "Add to queue", "\uE710", () => Session.Daemon.ChangeQueue(new QueueContext { Tracks = keys }, QueueMode.Append));
        Extras.AddJamItems(menu, keys.Keys.ToList());
        if (Session.CanEditPlaylists) AddPlaylistSubmenu(menu, tracks);
        if (Session.FavoritesKnown)
        {
            Separate(menu);
            if (items.Any(item => !Session.IsFavorite(item.Key)))
                Add(menu, "Add to favorites", "\uEB51", () => Session.SetFavorites(items.Select(i => i.Key), true));
            if (items.Any(item => Session.IsFavorite(item.Key)))
                Add(menu, "Remove from favorites", "\uEB52", () => Session.SetFavorites(items.Select(i => i.Key), false));
        }
        if (Session.Capabilities.Downloads)
        {
            Separate(menu);
            if (tracks.Any(t => !t.Offline))
                Add(menu, "Download", "\uE896", () => _ = DownloadAsync(tracks));
            if (tracks.Any(t => t.Offline))
                Add(menu, "Remove downloads", "\uE74D", () => _ = RemoveDownloadsAsync(tracks));
        }
        if (Session.Capabilities.DeleteFromDisk)
        {
            Separate(menu);
            Add(menu, "Delete", "\uE74D", () => _ = DeleteTracksAsync(tracks));
        }
        if (items.Count == 1) items[0].Owner.ExtraActions?.Invoke(menu, items[0]);
        return menu;
    }

    public static void AddPlaylistSubmenu(MenuFlyout menu, TrackInfo[] tracks) =>
        AddPlaylistSubmenu(menu, () => Task.FromResult(tracks));

    public static void AddPlaylistSubmenu(MenuFlyout menu, Func<Task<TrackInfo[]>> loadTracks)
    {
        var sourceId = Session.Source?.Id;
        var submenu = new MenuFlyoutSubItem { Text = WireText.T("Add to playlist"), Icon = new FontIcon { Glyph = "\uE8F4" } };
        var create = new MenuFlyoutItem { Text = WireText.T("New playlist…"), Icon = new FontIcon { Glyph = "\uE710" } };
        create.Click += async (_, _) =>
        {
            try
            {
                var tracks = await loadTracks();
                if (Session.Source?.Id != sourceId) return;
                if (tracks.Length > 0) await CreatePlaylistAsync(tracks.Select(track => track.Key));
            }
            catch (RpcException error)
            {
                Session.Error(error);
            }
        };
        submenu.Items.Add(create);
        if (Session.Playlists.Playlists.Count > 0) submenu.Items.Add(new MenuFlyoutSeparator());
        foreach (var playlist in Session.Playlists.Playlists.Take(30))
        {
            var entry = new MenuFlyoutItem { Text = playlist.Name, Tag = "data" };
            entry.Click += async (_, _) =>
            {
                try
                {
                    var tracks = await loadTracks();
                    if (Session.Source?.Id != sourceId) return;
                    if (tracks.Length > 0) await AddToPlaylistAsync(playlist, tracks);
                }
                catch (RpcException error)
                {
                    Session.Error(error);
                }
            };
            submenu.Items.Add(entry);
        }
        menu.Items.Add(submenu);
    }

    public static async Task AddToPlaylistAsync(PlaylistInfo playlist, TrackInfo[] tracks)
    {
        var request = new AddPlaylistTracksRequest { Id = playlist.Id };
        request.Keys.AddRange(tracks.Select(track => track.Key));
        if (await Session.Try(token => Session.Daemon.Api.AddPlaylistTracksAsync(request, cancellationToken: token).ResponseAsync))
        {
            Session.Notify(tracks.Length == 1 ? $"Added to {playlist.Name}" : $"Added {tracks.Length} songs to {playlist.Name}",
                InfoBarSeverity.Success);
            await Session.RefreshPlaylistsAsync();
        }
    }

    public static async Task<string?> CreatePlaylistAsync(IEnumerable<string>? keys = null, string? folder = null)
    {
        var name = await Dialogs.AskNameAsync("New playlist", "Playlist name", "", "Create");
        if (name is null) return null;
        string? created = null;
        await Session.Try(async token =>
        {
            var request = new CreatePlaylistRequest { Name = name };
            if (keys is not null) request.Keys.AddRange(keys);
            created = (await Session.Daemon.Api.CreatePlaylistAsync(request, cancellationToken: token)).Id;
            if (folder is not null)
                await Session.Daemon.Api.MovePlaylistAsync(new MovePlaylistRequest { PlaylistId = created, FolderId = folder },
                    cancellationToken: token);
        });
        await Session.RefreshPlaylistsAsync();
        return created;
    }

    public static async Task RenamePlaylistAsync(PlaylistInfo playlist)
    {
        var name = await Dialogs.AskNameAsync("Rename playlist", "Playlist name", playlist.Name, "Rename");
        if (name is null || name == playlist.Name) return;
        await Session.Try(token => Session.Daemon.Api.RenamePlaylistAsync(
            new RenamePlaylistRequest { Id = playlist.Id, Name = name }, cancellationToken: token).ResponseAsync);
        await Session.RefreshPlaylistsAsync();
    }

    public static async Task<bool> DeletePlaylistAsync(PlaylistInfo playlist)
    {
        if (!await Dialogs.ConfirmDestructiveAsync($"Delete “{playlist.Name}”?",
                "The playlist is removed from your library. Its songs stay where they are.", "Delete")) return false;
        var deleted = await Session.Try(token => Session.Daemon.Api.DeletePlaylistAsync(
            new PlaylistId { Id = playlist.Id }, cancellationToken: token).ResponseAsync);
        await Session.RefreshPlaylistsAsync();
        return deleted;
    }

    public static void PlaylistMenu(MenuFlyout menu, PlaylistInfo playlist)
    {
        Add(menu, "Play", "\uE768", () => Session.Daemon.Play(new QueueContext { Playlist = new QueueContext.Types.Id { Id_ = playlist.Id } }));
        Add(menu, "Add to queue", "\uE710", () => Session.Daemon.ChangeQueue(
            new QueueContext { Playlist = new QueueContext.Types.Id { Id_ = playlist.Id } }, QueueMode.Append));
        if (Session.Capabilities.PlaylistRadio)
            Add(menu, "Start playlist radio", "\uE93E", () => Session.Daemon.Play(new QueueContext
            {
                PlaylistRadio = new QueueContext.Types.Id { Id_ = playlist.Id },
            }));
        if (!Session.CanEditPlaylists) return;
        Separate(menu);
        Add(menu, "Rename…", "\uE8AC", () => _ = RenamePlaylistAsync(playlist));
        if (Session.Capabilities.Folders) Add(menu, "Move to folder…", "\uE8DE", () => _ = MoveToFolderAsync(playlist));
        Add(menu, "Delete", "\uE74D", () => _ = DeletePlaylistAsync(playlist));
    }

    public static async Task MoveToFolderAsync(PlaylistInfo playlist)
    {
        var folders = Session.Playlists.Folders.Select(folder => new Choice<string>(folder.Name, folder.Id))
            .Prepend(new Choice<string>(WireText.T("No folder"), "")).ToArray();
        var original = Session.Playlists.Folders.FirstOrDefault(folder => folder.PlaylistIds.Contains(playlist.Id))?.Id ?? "";
        var picker = new ComboBox
        {
            Header = WireText.T("Folder"), ItemsSource = folders, HorizontalAlignment = HorizontalAlignment.Stretch,
            SelectedItem = folders.FirstOrDefault(folder => folder.Value == original), MinWidth = 320,
        };
        if (await Dialogs.ShowAsync(Dialogs.Create($"Move “{playlist.Name}”", picker, "Move")) != ContentDialogResult.Primary ||
            picker.SelectedItem is not Choice<string> selected || selected.Value == original) return;
        var move = new MovePlaylistRequest { PlaylistId = playlist.Id };
        if (selected.Value.Length > 0) move.FolderId = selected.Value;
        await Session.Try(token => Session.Daemon.Api.MovePlaylistAsync(move, cancellationToken: token).ResponseAsync);
        await Session.RefreshPlaylistsAsync();
    }

    /// <summary>The source's own verbs on an entry: rate, save to its library, follow, drop from its history.</summary>
    public static void CatalogActionsMenu(MenuFlyout menu, CatalogActions? actions)
    {
        if (actions is null) return;
        var capabilities = Session.Capabilities;
        if (capabilities.Rate && actions.HasRateRef)
        {
            Separate(menu);
            var liked = actions.HasRating && actions.Rating == Rating.Like;
            var disliked = actions.HasRating && actions.Rating == Rating.Dislike;
            Add(menu, liked ? "Remove like" : "Like", "\uE8E1", () => _ = RateAsync(actions.RateRef, liked ? Rating.None : Rating.Like));
            Add(menu, disliked ? "Remove dislike" : "Dislike", "\uE8E0", () => _ = RateAsync(actions.RateRef, disliked ? Rating.None : Rating.Dislike));
        }
        if (capabilities.Save && actions.HasSaveRef)
        {
            var saved = actions.HasSaved && actions.Saved;
            Add(menu, saved ? "Remove from library" : "Save to library", saved ? "\uE74D" : "\uE710", async () =>
            {
                if (await Session.Try(token => Session.Daemon.Api.SaveAsync(new SaveRequest { ItemRef = actions.SaveRef, Saved = !saved }, cancellationToken: token).ResponseAsync))
                    Session.Notify(saved ? "Removed from your library" : "Saved to your library", InfoBarSeverity.Success);
            });
        }
        if (capabilities.Follow && actions.HasFollowRef)
        {
            var followed = actions.HasFollowed && actions.Followed;
            Add(menu, followed ? "Unfollow" : "Follow", followed ? "\uE8F8" : "\uE8FA", async () =>
            {
                if (await Session.Try(token => Session.Daemon.Api.FollowAsync(new FollowRequest { ArtistRef = actions.FollowRef, Follow = !followed }, cancellationToken: token).ResponseAsync))
                    Session.Notify(followed ? "Unfollowed" : "Following", InfoBarSeverity.Success);
            });
        }
        if (capabilities.RemoveFromHistory && actions.HasHistoryToken)
            Add(menu, "Remove from history", "\uE81C", async () =>
            {
                if (await Session.Try(token => Session.Daemon.Api.RemoveFromHistoryAsync(new RemoveFromHistoryRequest { Token = actions.HistoryToken }, cancellationToken: token).ResponseAsync))
                    Session.Notify("Removed from your history");
            });
    }

    private static int SeamOverlap(IReadOnlyList<string> previous, IReadOnlyList<string> next)
    {
        var max = Math.Min(previous.Count, next.Count);
        for (var overlap = max; overlap > 0; overlap--)
        {
            var match = true;
            for (var i = 0; i < overlap; i++)
            {
                if (!string.Equals(previous[previous.Count - overlap + i], next[i], StringComparison.Ordinal))
                {
                    match = false;
                    break;
                }
            }
            if (match) return overlap;
        }
        return 0;
    }

    private static bool IsCatalogPageRefusal(StatusCode? status) =>
        status is StatusCode.FailedPrecondition or StatusCode.InvalidArgument or StatusCode.NotFound;

    /// <summary>Plays a source's album or playlist whole: its first page replaces the queue and later pages follow it.</summary>
    public static async Task PlayCatalogAsync(CatalogItemKind kind, string id, bool? shuffle = null)
    {
        try
        {
            var continuation = "";
            var tail = new List<string>();
            var first = true;
            var daemon = Session.Daemon;
            // Reserve a generation up front so overlapping PlayCatalogAsync calls supersede each other even before page 1 returns.
            var expected = daemon.ReserveQueueGeneration();
            for (var page = 0; page < 50; page++)
            {
                var request = new CatalogDetailRequest { Kind = kind, Id = id };
                if (continuation.Length > 0) request.Continuation = continuation;
                var detail = await daemon.Api.GetCatalogDetailAsync(request, cancellationToken: Session.Lifetime);
                // Another Play replaced the queue meanwhile; the rest of this catalog is not wanted there.
                if (daemon.QueueGeneration != expected) return;
                var pageKeys = detail.Tracks.Select(track => track.Key).ToList();
                var skip = SeamOverlap(tail, pageKeys);
                var keys = new QueueContext.Types.TrackKeys();
                for (var i = skip; i < pageKeys.Count; i++) keys.Keys.Add(pageKeys[i]);
                if (keys.Keys.Count > 0)
                {
                    if (first)
                    {
                        var (ok, status, claimed) = await daemon.TryChangeQueueAsync(new QueueContext { Tracks = keys }, QueueMode.Replace, shuffle);
                        if (daemon.QueueGeneration != claimed) return;
                        expected = claimed;
                        if (ok)
                        {
                            first = false;
                            tail = pageKeys;
                        }
                        else if (!IsCatalogPageRefusal(status))
                        {
                            return;
                        }
                    }
                    else
                    {
                        var (ok, status, _) = await daemon.TryChangeQueueAsync(new QueueContext { Tracks = keys }, QueueMode.Append);
                        if (daemon.QueueGeneration != expected) return;
                        if (ok) tail = pageKeys;
                        else if (!IsCatalogPageRefusal(status)) return;
                    }
                }
                else if (pageKeys.Count > 0)
                {
                    tail = pageKeys;
                }
                var next = detail.HasContinuation ? detail.Continuation : "";
                if (next.Length == 0 || next == continuation) break;
                continuation = next;
            }
            if (first) Session.Notify("There's nothing to play here.", InfoBarSeverity.Warning);
        }
        catch (RpcException error)
        {
            Session.Error(error);
        }
    }

    public static async Task ShareAsync(TrackInfo track)
    {
        try
        {
            var link = await Session.Daemon.Api.GetTrackWebUrlAsync(new TrackWebUrlRequest { Key = track.Key }, cancellationToken: Session.Lifetime);
            CopyLink(link.HasUrl ? link.Url : null, "Couldn't find a page for this song.");
        }
        catch (RpcException error)
        {
            Session.Error(error);
        }
    }

    public static async Task ShareAlbumAsync(string albumId, TrackInfo? fallback)
    {
        try
        {
            var link = await Session.Daemon.Api.GetAlbumWebUrlAsync(new AlbumWebUrlRequest { Id = albumId }, cancellationToken: Session.Lifetime);
            if (!link.HasUrl && fallback is not null)
                link = await Session.Daemon.Api.GetTrackWebUrlAsync(new TrackWebUrlRequest { Key = fallback.Key }, cancellationToken: Session.Lifetime);
            CopyLink(link.HasUrl ? link.Url : null, "Couldn't find a page for this album.");
        }
        catch (RpcException error)
        {
            Session.Error(error);
        }
    }

    private static void CopyLink(string? url, string missing)
    {
        if (string.IsNullOrEmpty(url))
        {
            Session.Notify(missing, InfoBarSeverity.Warning);
            return;
        }
        if (TryCopyText(url))
            Session.Notify("Link copied", InfoBarSeverity.Success);
    }

    public static async Task RateAsync(string itemRef, Rating rating)
    {
        var sourceId = Session.Source?.Id;
        if (await Session.Try(token => Session.Daemon.Api.RateAsync(new RateRequest { ItemRef = itemRef, Rating = rating }, cancellationToken: token).ResponseAsync))
        {
            if (rating is Rating.Like or Rating.None && Session.Source?.Id == sourceId)
                Session.ApplyLocalFavorite(itemRef, rating == Rating.Like);
            Session.Notify(rating == Rating.Like ? "Liked" : rating == Rating.Dislike ? "Disliked" : "Rating removed");
        }
    }

    /// <summary>Tells the source not to suggest the playing song again, then moves on if the call succeeded.</summary>
    public static async Task DontRecommendAsync(TrackInfo track)
    {
        if (await Session.Try(token => Session.Daemon.Api.DontRecommendAsync(new DontRecommendRequest { Key = track.Key }, cancellationToken: token).ResponseAsync))
            Session.Daemon.Next();
    }

    public static async Task DownloadAsync(TrackInfo[] tracks)
    {
        var request = new DownloadRequest();
        request.Keys.AddRange(tracks.Where(track => !track.Offline).Select(track => track.Key));
        if (request.Keys.Count == 0)
        {
            Session.Notify("Already downloaded");
            return;
        }
        if (await Session.Try(token => Session.Daemon.Api.StartDownloadsAsync(request, cancellationToken: token).ResponseAsync))
            Session.Notify(request.Keys.Count == 1 ? "Downloading 1 song…" : $"Downloading {request.Keys.Count} songs…");
    }

    public static async Task RemoveDownloadsAsync(TrackInfo[] tracks)
    {
        foreach (var track in tracks.Where(track => track.Offline))
            if (!await Session.Try(token => Session.Daemon.Api.RemoveDownloadAsync(new TrackRef { Key = track.Key }, cancellationToken: token).ResponseAsync))
                return;
        Session.Notify("Downloads removed");
    }

    public static async Task DeleteTracksAsync(TrackInfo[] tracks)
    {
        var what = tracks.Length == 1 ? $"“{tracks[0].Title}”" : $"{tracks.Length} songs";
        if (!await Dialogs.ConfirmDestructiveAsync($"Delete {what}?", "The files are deleted from this PC. This can't be undone.", "Delete")) return;
        var request = new DeleteTracksRequest { FromDisk = true };
        request.Keys.AddRange(tracks.Select(track => track.Key));
        if (await Session.Try(token => Session.Daemon.Api.DeleteTracksAsync(request, cancellationToken: token).ResponseAsync))
            Session.Notify(tracks.Length == 1 ? "Song deleted" : $"{tracks.Length} songs deleted");
    }

    public static async Task<bool> DeleteAlbumAsync(AlbumInfo album)
    {
        var disk = Session.Capabilities.DeleteFromDisk;
        if (!await Dialogs.ConfirmDestructiveAsync($"{(disk ? "Delete" : "Remove")} “{album.Title}”?",
                disk ? "Its files are deleted from this PC. This can't be undone." : "It's removed from Kopuz's cache; the source keeps it.",
                disk ? "Delete" : "Remove")) return false;
        return await Session.Try(token => Session.Daemon.Api.DeleteAlbumAsync(new DeleteAlbumRequest { Id = album.Id, FromDisk = disk },
            cancellationToken: token).ResponseAsync);
    }

    /// <summary>A cover travels in one gRPC message, which kopuzd caps at tonic's default 4 MiB; leave room for the
    /// rest of the message.</summary>
    private const long MaxImageBytes = 4 * 1024 * 1024 - 64 * 1024;

    public static async Task UploadArtworkAsync(ArtworkTarget target)
    {
        try
        {
            if (await Dialogs.PickImageAsync() is not { } file) return;
            using var stream = await file.OpenStreamForReadAsync();
            if (stream.Length is 0 or > MaxImageBytes)
            {
                Session.Notify("Choose an image no larger than 3.9 MB.", InfoBarSeverity.Warning);
                return;
            }
            var bytes = new byte[(int)stream.Length];
            await stream.ReadExactlyAsync(bytes, Session.Lifetime);
            var type = file.FileType.ToLowerInvariant() switch
            {
                ".png" => "image/png",
                ".webp" => "image/webp",
                _ => "image/jpeg",
            };
            if (await Session.Try(token => Session.Daemon.Api.UploadArtworkAsync(new ArtworkUpload
                {
                    Target = target, ContentType = type, Bytes = ByteString.CopyFrom(bytes),
                }, cancellationToken: token).ResponseAsync))
            {
                ClearArtworkTarget(target);
                Session.Notify("Cover updated", InfoBarSeverity.Success);
            }
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or System.Runtime.InteropServices.COMException)
        {
            Session.Notify(error.Message, InfoBarSeverity.Error);
        }
    }

    public static async Task RemoveArtworkAsync(ArtworkTarget target)
    {
        if (await Session.Try(token => Session.Daemon.Api.RemoveArtworkAsync(target, cancellationToken: token).ResponseAsync))
        {
            ClearArtworkTarget(target);
            Session.Notify("Cover removed");
        }
    }

    private static void ClearArtworkTarget(ArtworkTarget target)
    {
        var prefix = target.EntityCase switch
        {
            ArtworkTarget.EntityOneofCase.Album => $"album:{target.Album}",
            ArtworkTarget.EntityOneofCase.ArtistKey => $"artist:{target.ArtistKey}",
            ArtworkTarget.EntityOneofCase.Playlist => $"playlist:{target.Playlist}",
            _ => null,
        };
        Art.Clear(prefix);
    }

    /// <summary>Everything the daemon knows about a song, read-only, with a way into the editor where tags can change.</summary>
    public static async Task ShowInfoAsync(TrackInfo track)
    {
        var cover = new Image { Width = 120, Height = 120, Stretch = Microsoft.UI.Xaml.Media.Stretch.UniformToFill };
        Art.SetSize(cover, 240);
        Art.SetKey(cover, Art.For(track));
        var facts = new Grid { ColumnSpacing = 16, RowSpacing = 6 };
        facts.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        facts.ColumnDefinitions.Add(new ColumnDefinition());
        void Fact(string label, string? value)
        {
            if (string.IsNullOrWhiteSpace(value)) return;
            var row = facts.RowDefinitions.Count;
            facts.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var name = new TextBlock { Text = WireText.T(label), Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") };
            var text = new TextBlock { Name = "MetaValue", Text = value, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true };
            Grid.SetRow(name, row);
            Grid.SetRow(text, row);
            Grid.SetColumn(text, 1);
            facts.Children.Add(name);
            facts.Children.Add(text);
        }
        Fact("Title", track.Title);
        Fact("Artist", track.Artist);
        Fact("Album", track.Album);
        Fact("Track", track.HasTrackNumber ? track.TrackNumber.ToString() : null);
        Fact("Disc", track.HasDiscNumber ? track.DiscNumber.ToString() : null);
        Fact("Length", track.HasDurationMs && track.DurationMs > 0 ? Format.Duration(track.DurationMs) : null);
        Fact("Format", track.HasFormat ? track.Format : null);
        Fact("Sample rate", track.Khz > 0 ? $"{track.Khz / 1000.0:0.#} kHz" : null);
        Fact("Bit depth", track.BitDepth > 0 ? $"{track.BitDepth}-bit" : null);
        Fact("Bitrate", track.Bitrate > 0 ? $"{track.Bitrate} kbps" : null);
        Fact("Plays", track.HasPlays ? track.Plays : null);
        Fact("Downloaded", track.Offline ? WireText.T("Yes") : track.Cached ? WireText.T("Cached") : null);
        Fact("MusicBrainz release", track.HasMusicbrainzReleaseId ? track.MusicbrainzReleaseId : null);
        Fact("MusicBrainz recording", track.HasMusicbrainzRecordingId ? track.MusicbrainzRecordingId : null);
        Fact("MusicBrainz track", track.HasMusicbrainzTrackId ? track.MusicbrainzTrackId : null);
        Fact("Location", track.Uid);
        var body = new StackPanel
        {
            Spacing = 16, MinWidth = 420,
            Children =
            {
                new Border
                {
                    Width = 120, Height = 120, CornerRadius = new CornerRadius(8), Child = cover,
                    Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorSecondaryBrush"),
                },
                facts,
            },
        };
        var editable = Session.Capabilities.EditTags && track.Kind == TrackKind.Normal;
        var dialog = Dialogs.Create("Song info", new ScrollViewer { Content = body, MaxHeight = 520 }, editable ? "Edit…" : "", "Close");
        dialog.DefaultButton = ContentDialogButton.Close;
        if (await Dialogs.ShowAsync(dialog) == ContentDialogResult.Primary && editable) await EditMetadataAsync(track);
    }

    public static async Task ChangeDownloadAsync(TrackInfo track)
    {
        var done = await Session.Try(token => track.Offline
            ? Session.Daemon.Api.RemoveDownloadAsync(new TrackRef { Key = track.Key }, cancellationToken: token).ResponseAsync
            : Session.Daemon.Api.StartDownloadsAsync(new DownloadRequest { Keys = { track.Key } }, cancellationToken: token).ResponseAsync);
        if (done) Session.Notify(track.Offline ? "Download removed" : $"Downloading {track.Title}…");
    }

    public static async Task RefreshLibraryAsync()
    {
        var capabilities = Session.Capabilities;
        if (!Session.Daemon.Connected || !(capabilities.ScanFolders || capabilities.Sync)) return;
        try
        {
            await Session.Daemon.Api.StartJobAsync(new StartJobRequest
            {
                Kind = capabilities.ScanFolders ? JobKind.Scan : JobKind.LibrarySync,
            }, cancellationToken: Session.Lifetime);
            Session.Notify(capabilities.ScanFolders ? "Scanning your music folders…" : "Syncing your library…");
        }
        catch (RpcException error) when (error.StatusCode == StatusCode.AlreadyExists)
        {
            Session.Notify("Your library is already refreshing.");
        }
        catch (RpcException error)
        {
            Session.Error(error);
        }
    }

    public static async Task AddMusicFolderAsync()
    {
        if (!Session.Daemon.Connected) return;
        try
        {
            var services = await Session.Daemon.Api.GetServicesAsync(new GetServicesRequest(), cancellationToken: Session.Lifetime);
            var service = services.Services.FirstOrDefault(item => item.Id == "folders");
            var field = service?.Fields.FirstOrDefault(spec => spec.Kind?.Tag == FieldKindTag.Directories);
            if (service is null || field is null)
            {
                Session.Notify("This version of Kopuz can't add music folders.", InfoBarSeverity.Warning);
                return;
            }
            if (await Dialogs.PickFolderAsync() is not { } folder) return;
            var draft = new SourceDraft { Service = service.Id, Name = folder.Name };
            draft.Values.Add(new FieldValue { Key = field.Key, Value = System.Text.Json.JsonSerializer.Serialize(new[] { folder.Path }) });
            var source = await Session.Daemon.Api.UpsertSourceAsync(draft, cancellationToken: Session.Lifetime);
            if (!source.Active)
                await Session.Daemon.Api.SelectSourceAsync(new SourceId { Id = source.Id }, cancellationToken: Session.Lifetime);
            Session.Notify($"Added {folder.Name}. Kopuz is reading your music…", InfoBarSeverity.Success);
            await Session.RefreshAsync();
        }
        catch (RpcException error)
        {
            Session.Error(error);
        }
        catch (System.Runtime.InteropServices.COMException error)
        {
            Session.Notify(error.Message, InfoBarSeverity.Error);
        }
    }

    public static async Task EditMetadataAsync(TrackInfo track)
    {
        var title = new TextBox { Header = WireText.T("Title"), Text = track.Title };
        var artist = new TextBox { Header = WireText.T("Artist"), Text = track.Artist };
        var album = new TextBox { Header = WireText.T("Album"), Text = track.Album };
        var number = new TextBox { Header = WireText.T("Track"), Text = track.HasTrackNumber ? track.TrackNumber.ToString() : "", PlaceholderText = "1" };
        var disc = new TextBox { Header = WireText.T("Disc"), Text = track.HasDiscNumber ? track.DiscNumber.ToString() : "", PlaceholderText = "1" };
        var numbers = new Grid { ColumnSpacing = 12, ColumnDefinitions = { new ColumnDefinition(), new ColumnDefinition() } };
        Grid.SetColumn(disc, 1);
        numbers.Children.Add(number);
        numbers.Children.Add(disc);

        var cover = new Image { Width = 96, Height = 96, Stretch = Microsoft.UI.Xaml.Media.Stretch.UniformToFill };
        Art.SetSize(cover, 192);
        Art.SetKey(cover, Art.For(track));
        var coverFrame = new Border
        {
            Width = 96, Height = 96, CornerRadius = new CornerRadius(6), Child = cover,
            Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorSecondaryBrush"),
        };
        var coverNote = new TextBlock { Text = WireText.T(track.Artwork is null ? "No cover" : "Current cover"), Opacity = .7 };
        var choose = new Button { Content = WireText.T("Choose image…") };
        var remove = new Button { Content = WireText.T("Remove"), IsEnabled = track.Artwork is not null };
        StorageFile? file = null;
        var removeCover = false;
        choose.Click += async (_, _) =>
        {
            try
            {
                if (await Dialogs.PickImageAsync() is not { } selected) return;
                var props = await selected.GetBasicPropertiesAsync();
                if (props.Size is 0 or > MaxImageBytes)
                {
                    coverNote.Text = WireText.T("Choose an image no larger than 3.9 MB.");
                    return;
                }
                file = selected;
                removeCover = false;
                remove.IsEnabled = true;
                coverNote.Text = file.Name;
                using var read = await file.OpenReadAsync();
                var preview = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage { DecodePixelWidth = 192 };
                await preview.SetSourceAsync(read);
                Art.SetKey(cover, null);
                cover.Source = preview;
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException or System.Runtime.InteropServices.COMException)
            {
                coverNote.Text = error.Message;
            }
        };
        remove.Click += (_, _) =>
        {
            file = null;
            removeCover = track.Artwork is not null;
            Art.SetKey(cover, null);
            cover.Source = null;
            coverNote.Text = WireText.T(removeCover ? "The cover will be removed" : "No cover");
            remove.IsEnabled = false;
        };
        var coverRow = new StackPanel
        {
            Orientation = Orientation.Horizontal, Spacing = 16,
            Children =
            {
                coverFrame,
                new StackPanel { Spacing = 8, VerticalAlignment = VerticalAlignment.Center, Children = { coverNote, new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { choose, remove } } } },
            },
        };
        var body = new StackPanel { Spacing = 12, MinWidth = 400, Children = { coverRow, title, artist, album, numbers } };
        if (track.Credits.Count > 1)
        {
            body.Children.Add(new TextBlock
            {
                Text = WireText.T("Changing Artist replaces all artist credits on this file."),
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
                TextWrapping = TextWrapping.Wrap,
            });
        }
        var saved = await Dialogs.EditAsync("Edit info", body, async token =>
        {
            if (!TryParsePositiveUint(number.Text, out var parsedTrack)) return "Track number must be a positive whole number.";
            if (!TryParsePositiveUint(disc.Text, out var parsedDisc)) return "Disc number must be a positive whole number.";
            var patch = new TrackMetadataPatch { Key = track.Key };
            var newTitle = title.Text.Trim();
            var newArtist = artist.Text.Trim();
            var newAlbum = album.Text.Trim();
            if (newTitle != track.Title) patch.Title = newTitle;
            if (newArtist != track.Artist) patch.Artist = newArtist;
            if (newAlbum != track.Album) patch.Album = newAlbum;
            if (parsedTrack is null)
            {
                if (track.HasTrackNumber) patch.UnsetTrackNumber = true;
            }
            else if (!track.HasTrackNumber || parsedTrack.Value != track.TrackNumber)
            {
                patch.TrackNumber = parsedTrack.Value;
            }
            if (parsedDisc is null)
            {
                if (track.HasDiscNumber) patch.UnsetDiscNumber = true;
            }
            else if (!track.HasDiscNumber || parsedDisc.Value != track.DiscNumber)
            {
                patch.DiscNumber = parsedDisc.Value;
            }
            if (file is { } selected)
            {
                try
                {
                    using var stream = await selected.OpenStreamForReadAsync();
                    if (stream.Length is 0 or > MaxImageBytes) return "Choose an image no larger than 3.9 MB.";
                    var bytes = new byte[(int)stream.Length];
                    await stream.ReadExactlyAsync(bytes, token);
                    patch.Cover = new ArtworkChange { Set = ByteString.CopyFrom(bytes) };
                }
                catch (Exception error) when (error is IOException or UnauthorizedAccessException)
                {
                    return error.Message;
                }
            }
            else if (removeCover) patch.Cover = new ArtworkChange { Remove = new Unit() };
            if (patch.HasTitle || patch.HasArtist || patch.HasAlbum || patch.HasDiscNumber || patch.HasTrackNumber ||
                patch.UnsetDiscNumber || patch.UnsetTrackNumber || patch.Cover is not null)
                await Session.Daemon.Api.UpdateTrackMetadataAsync(patch, cancellationToken: token);
            return null;
        });
        if (saved && (file is not null || removeCover))
        {
            Art.Clear($"track:{track.Key}");
            if (track.AlbumId.Length > 0) Art.Clear($"album:{track.AlbumId}");
        }
    }

    private static bool TryParsePositiveUint(string input, out uint? value)
    {
        var trimmed = input.Trim();
        if (trimmed.Length == 0)
        {
            value = null;
            return true;
        }
        if (uint.TryParse(trimmed, out var parsed) && parsed >= 1)
        {
            value = parsed;
            return true;
        }
        value = null;
        return false;
    }
}

internal static class Tiles
{
    public static Tile Album(AlbumInfo album) => new()
    {
        Title = album.Title,
        Subtitle = Format.Join(album.Artist, album.Year > 0 ? album.Year.ToString() : null),
        ArtKey = Art.For(album),
        Glyph = "\uE93C",
        Value = album,
        Open = () => Session.Navigate(typeof(Pages.DetailPage), new Detail.Album(album.Id, album)),
        Play = () => Session.Daemon.Play(new QueueContext { Album = new QueueContext.Types.Id { Id_ = album.Id } }),
        Menu = menu =>
        {
            var context = new QueueContext { Album = new QueueContext.Types.Id { Id_ = album.Id } };
            Actions.Add(menu, "Play", "\uE768", () => Session.Daemon.Play(context));
            Actions.Add(menu, "Play next", "\uE893", () => Session.Daemon.ChangeQueue(context, QueueMode.PlayNext));
            Actions.Add(menu, "Add to queue", "\uE710", () => Session.Daemon.ChangeQueue(context, QueueMode.Append));
            if (Session.Capabilities.AlbumRadio)
                Actions.Add(menu, "Start album radio", "\uE93E", () => Session.Daemon.Play(new QueueContext
                {
                    AlbumRadio = new QueueContext.Types.Id { Id_ = album.Id },
                }));
            if (album.HasArtistKey)
            {
                Actions.Separate(menu);
                Actions.Add(menu, "Go to artist", "\uE77B", () => Session.Navigate(typeof(Pages.ArtistPage),
                    new ArtistInfo { Key = album.ArtistKey, Name = album.Artist }));
            }
        },
    };

    public static Tile Artist(ArtistInfo artist) => new()
    {
        Title = artist.Name,
        Subtitle = artist.AlbumCount > 0 ? Format.Count(artist.AlbumCount, "album") : artist.TrackCount > 0 ? Format.Count(artist.TrackCount, "song") : "",
        ArtKey = artist.Artwork is null ? null : Art.For(artist),
        Glyph = "\uE77B",
        Round = true,
        Value = artist,
        Open = () => Session.Navigate(typeof(Pages.ArtistPage), artist),
        Play = artist.Key.Length > 0 ? () => Session.Daemon.Play(new QueueContext { ArtistKey = artist.Key }) : null,
        Menu = menu =>
        {
            if (artist.Key.Length == 0) return;
            Actions.Add(menu, "Play", "\uE768", () => Session.Daemon.Play(new QueueContext { ArtistKey = artist.Key }));
            Actions.Add(menu, "Add to queue", "\uE710", () => Session.Daemon.ChangeQueue(new QueueContext { ArtistKey = artist.Key }, QueueMode.Append));
            Actions.Add(menu, "Refresh artwork", "\uE72C", () => _ = Extras.RefreshArtistArtworkAsync(artist.Key));
            if (Session.Capabilities.ArtistRadio)
                Actions.Add(menu, "Start artist radio", "\uE93E", () => Session.Daemon.Play(new QueueContext
                {
                    ArtistRadio = new QueueContext.Types.Key { Key_ = artist.Key },
                }));
        },
    };

    public static Tile Playlist(PlaylistInfo playlist) => new()
    {
        Title = playlist.Name,
        Subtitle = Format.Count(playlist.TrackKeys.Count, "song"),
        ArtKey = Art.For(playlist),
        Glyph = "\uE8FD",
        Value = playlist,
        Open = () => Session.Navigate(typeof(Pages.DetailPage), new Detail.Playlist(playlist.Id)),
        Play = () => Session.Daemon.Play(new QueueContext { Playlist = new QueueContext.Types.Id { Id_ = playlist.Id } }),
        Menu = menu => Actions.PlaylistMenu(menu, playlist),
    };

    public static Tile Folder(PlaylistFolderInfo folder) => new()
    {
        Title = folder.Name,
        Subtitle = Format.Count(folder.PlaylistIds.Count, "playlist"),
        Glyph = "\uE8B7",
        Value = folder,
        Open = () => Session.Navigate(typeof(Pages.PlaylistsPage), folder.Id),
        Menu = menu =>
        {
            if (!Session.CanEditPlaylists) return;
            Actions.Add(menu, "Rename…", "\uE8AC", async () =>
            {
                var name = await Dialogs.AskNameAsync("Rename folder", "Folder name", folder.Name, "Rename");
                if (name is null) return;
                await Session.Try(token => Session.Daemon.Api.RenamePlaylistFolderAsync(
                    new RenamePlaylistFolderRequest { Id = folder.Id, Name = name }, cancellationToken: token).ResponseAsync);
                await Session.RefreshPlaylistsAsync();
            });
            Actions.Add(menu, "Delete", "\uE74D", async () =>
            {
                if (!await Dialogs.ConfirmDestructiveAsync($"Delete “{folder.Name}”?", "Its playlists go back to the main list.", "Delete")) return;
                await Session.Try(token => Session.Daemon.Api.DeletePlaylistFolderAsync(
                    new PlaylistFolderId { Id = folder.Id }, cancellationToken: token).ResponseAsync);
                await Session.RefreshPlaylistsAsync();
            });
        },
    };

    public static Tile Catalog(CatalogItem item)
    {
        if (item.Track is { } track)
        {
            void PlaySong() => Session.Daemon.Play(Session.Capabilities.TrackRadio
                ? new QueueContext { TrackRadio = new QueueContext.Types.Key { Key_ = track.Key } }
                : new QueueContext { Tracks = new QueueContext.Types.TrackKeys { Keys = { track.Key } } });
            return new Tile
            {
                Title = track.Title, Subtitle = track.Artist, ArtKey = Art.For(track), Value = item,
                Open = PlaySong,
                Play = PlaySong,
                Menu = menu =>
                {
                    var single = new QueueContext { Tracks = new QueueContext.Types.TrackKeys { Keys = { track.Key } } };
                    Actions.Add(menu, "Play next", "\uE893", () => Session.Daemon.ChangeQueue(single, QueueMode.PlayNext));
                    Actions.Add(menu, "Add to queue", "\uE710", () => Session.Daemon.ChangeQueue(single, QueueMode.Append));
                    if (Session.CanEditPlaylists) Actions.AddPlaylistSubmenu(menu, [track]);
                    Actions.Add(menu, "Share", "\uE72D", () => _ = Actions.ShareAsync(track));
                    Actions.CatalogActionsMenu(menu, item.Actions);
                },
            };
        }
        var playable = item.Kind is CatalogItemKind.CatalogItemAlbum or CatalogItemKind.CatalogItemPlaylist;
        return new Tile
        {
            Title = item.Title,
            Subtitle = item.Subtitle ?? "",
            ArtKey = Art.For(item),
            Round = item.Kind == CatalogItemKind.CatalogItemArtist,
            Glyph = item.Kind switch
            {
                CatalogItemKind.CatalogItemArtist => "\uE77B",
                CatalogItemKind.CatalogItemPlaylist => "\uE8FD",
                CatalogItemKind.CatalogItemAlbum => "\uE93C",
                CatalogItemKind.CatalogItemPodcast => "\uE720",
                CatalogItemKind.CatalogItemMood => "\uE8EC",
                _ => "\uE8D6",
            },
            Value = item,
            Open = () => Session.Navigate(typeof(Pages.DetailPage), new Detail.Catalog(item.Kind, item.Id, item.Title)),
            Play = playable ? () => _ = Actions.PlayCatalogAsync(item.Kind, item.Id) : null,
            Menu = menu =>
            {
                if (playable) Actions.Add(menu, "Play", "\uE768", () => _ = Actions.PlayCatalogAsync(item.Kind, item.Id));
                Actions.CatalogActionsMenu(menu, item.Actions);
            },
        };
    }

    public static Tile Station(RadioStationInfo station, Action<RadioStationInfo, RadioStreamInfo> play, Action<MenuFlyout> menu) => new()
    {
        Title = WireText.Key(station.Name),
        Subtitle = station.Description.Length > 0 ? WireText.Key(station.Description) : string.Join(", ", station.Tags.Take(3)),
        ArtKey = Art.For(station),
        Glyph = "\uEC05",
        Value = station,
        Open = () => play(station, station.Streams[0]),
        Play = () => play(station, station.Streams[0]),
        Menu = menu,
    };

    private static readonly Windows.UI.Color[] Washes =
    [
        Windows.UI.Color.FromArgb(255, 0x8E, 0x44, 0xAD), Windows.UI.Color.FromArgb(255, 0x2E, 0x86, 0xC1),
        Windows.UI.Color.FromArgb(255, 0xD3, 0x54, 0x00), Windows.UI.Color.FromArgb(255, 0x1E, 0x84, 0x49),
        Windows.UI.Color.FromArgb(255, 0xC0, 0x39, 0x2B), Windows.UI.Color.FromArgb(255, 0x6C, 0x34, 0x83),
        Windows.UI.Color.FromArgb(255, 0x0E, 0x66, 0x55), Windows.UI.Color.FromArgb(255, 0xB9, 0x77, 0x0E),
        Windows.UI.Color.FromArgb(255, 0x1A, 0x52, 0x76), Windows.UI.Color.FromArgb(255, 0x94, 0x31, 0x26),
    ];

    public static Tile Genre(string genre) => new()
    {
        Title = genre,
        Glyph = "\uE8D6",
        Wash = Washes[(int)((uint)genre.Aggregate(17, (hash, letter) => hash * 31 + char.ToLowerInvariant(letter)) % Washes.Length)],
        Value = genre,
        Open = () => Session.Navigate(typeof(Pages.DetailPage), new Detail.Genre(genre)),
        Play = () => Session.Daemon.Play(new QueueContext { Genre = new QueueContext.Types.Name { Name_ = genre } }),
    };
}
