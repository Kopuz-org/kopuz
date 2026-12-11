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
internal static class Actions
{
    public static void Add(MenuFlyout menu, string label, string glyph, Action action)
    {
        var item = new MenuFlyoutItem { Text = label, Icon = new FontIcon { Glyph = glyph } };
        item.Click += (_, _) => action();
        menu.Items.Add(item);
    }

    public static void Separate(MenuFlyout menu)
    {
        if (menu.Items.Count > 0 && menu.Items[^1] is not MenuFlyoutSeparator) menu.Items.Add(new MenuFlyoutSeparator());
    }

    public static void Show(MenuFlyout menu, FrameworkElement anchor, Windows.Foundation.Point? at = null)
    {
        if (menu.Items.Count == 0) return;
        if (at is { } point) menu.ShowAt(anchor, point);
        else menu.ShowAt(anchor);
    }

    public static MenuFlyout TrackMenu(TrackItem item)
    {
        var track = item.Track;
        var menu = new MenuFlyout();
        if (!Session.Daemon.Connected) return menu;
        var single = new QueueContext { Tracks = new QueueContext.Types.TrackKeys { Keys = { track.Key } } };
        Add(menu, "Play", "", () => item.Owner.Play(item));
        Add(menu, "Play next", "", () => Session.Daemon.ChangeQueue(single, QueueMode.PlayNext));
        Add(menu, "Add to queue", "", () => Session.Daemon.ChangeQueue(single, QueueMode.Append));
        Separate(menu);
        if (Session.FavoritesKnown)
        {
            var favorite = Session.IsFavorite(track.Key);
            Add(menu, favorite ? "Remove from favorites" : "Add to favorites", favorite ? "" : "",
                () => Session.SetFavorite(track.Key, !favorite));
        }
        if (Session.CanEditPlaylists) AddPlaylistSubmenu(menu, [track]);
        if (Session.Capabilities.TrackRadio)
            Add(menu, "Start track radio", "", () => Session.Daemon.Play(new QueueContext
            {
                TrackRadio = new QueueContext.Types.Key { Key_ = track.Key },
            }));
        Separate(menu);
        if (track.AlbumId.Length > 0)
            Add(menu, "Go to album", "", () => Session.Navigate(typeof(Pages.DetailPage), new Detail.Album(track.AlbumId)));
        var credit = track.Credits.FirstOrDefault(entry => entry.HasKey);
        if (credit is not null)
            Add(menu, "Go to artist", "", () => Session.Navigate(typeof(Pages.ArtistPage), new ArtistInfo { Key = credit.Key, Name = credit.Name }));
        Separate(menu);
        if (Session.Capabilities.Downloads)
            Add(menu, track.Offline ? "Remove download" : "Download", track.Offline ? "" : "", () => _ = ChangeDownloadAsync(track));
        if (Session.Capabilities.EditTags && track.Kind == TrackKind.Normal)
            Add(menu, "Edit info…", "", () => _ = EditMetadataAsync(track));
        item.Owner.ExtraActions?.Invoke(menu, item);
        if (menu.Items.Count > 0 && menu.Items[^1] is MenuFlyoutSeparator) menu.Items.RemoveAt(menu.Items.Count - 1);
        return menu;
    }

    public static MenuFlyout SelectionMenu(IReadOnlyList<TrackItem> items)
    {
        var menu = new MenuFlyout();
        if (items.Count == 0 || !Session.Daemon.Connected) return menu;
        var keys = items[0].Owner.Keys(items);
        Add(menu, "Play", "", () => Session.Daemon.Play(new QueueContext { Tracks = keys }));
        Add(menu, "Play next", "", () => Session.Daemon.ChangeQueue(new QueueContext { Tracks = keys }, QueueMode.PlayNext));
        Add(menu, "Add to queue", "", () => Session.Daemon.ChangeQueue(new QueueContext { Tracks = keys }, QueueMode.Append));
        if (Session.CanEditPlaylists) AddPlaylistSubmenu(menu, items.Select(item => item.Track).ToArray());
        if (Session.FavoritesKnown)
        {
            Add(menu, "Add to favorites", "", () =>
            {
                foreach (var item in items) Session.SetFavorite(item.Key, true);
            });
        }
        return menu;
    }

    public static void AddPlaylistSubmenu(MenuFlyout menu, TrackInfo[] tracks)
    {
        var submenu = new MenuFlyoutSubItem { Text = "Add to playlist", Icon = new FontIcon { Glyph = "" } };
        var create = new MenuFlyoutItem { Text = "New playlist…", Icon = new FontIcon { Glyph = "" } };
        create.Click += (_, _) => _ = CreatePlaylistAsync(tracks.Select(track => track.Key));
        submenu.Items.Add(create);
        if (Session.Playlists.Playlists.Count > 0) submenu.Items.Add(new MenuFlyoutSeparator());
        foreach (var playlist in Session.Playlists.Playlists.Take(30))
        {
            var entry = new MenuFlyoutItem { Text = playlist.Name };
            entry.Click += (_, _) => _ = AddToPlaylistAsync(playlist, tracks);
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
        if (!await Dialogs.ConfirmAsync($"Delete “{playlist.Name}”?",
                "The playlist is removed from your library. Its songs stay where they are.", "Delete")) return false;
        var deleted = await Session.Try(token => Session.Daemon.Api.DeletePlaylistAsync(
            new PlaylistId { Id = playlist.Id }, cancellationToken: token).ResponseAsync);
        await Session.RefreshPlaylistsAsync();
        return deleted;
    }

    public static void PlaylistMenu(MenuFlyout menu, PlaylistInfo playlist)
    {
        Add(menu, "Play", "", () => Session.Daemon.Play(new QueueContext { Playlist = new QueueContext.Types.Id { Id_ = playlist.Id } }));
        Add(menu, "Add to queue", "", () => Session.Daemon.ChangeQueue(
            new QueueContext { Playlist = new QueueContext.Types.Id { Id_ = playlist.Id } }, QueueMode.Append));
        if (Session.Capabilities.PlaylistRadio)
            Add(menu, "Start playlist radio", "", () => Session.Daemon.Play(new QueueContext
            {
                PlaylistRadio = new QueueContext.Types.Id { Id_ = playlist.Id },
            }));
        if (!Session.CanEditPlaylists) return;
        Separate(menu);
        Add(menu, "Rename…", "", () => _ = RenamePlaylistAsync(playlist));
        if (Session.Capabilities.Folders) Add(menu, "Move to folder…", "", () => _ = MoveToFolderAsync(playlist));
        Add(menu, "Delete", "", () => _ = DeletePlaylistAsync(playlist));
    }

    public static async Task MoveToFolderAsync(PlaylistInfo playlist)
    {
        var folders = Session.Playlists.Folders.Select(folder => new Choice<string>(folder.Name, folder.Id))
            .Prepend(new Choice<string>("No folder", "")).ToArray();
        var original = Session.Playlists.Folders.FirstOrDefault(folder => folder.PlaylistIds.Contains(playlist.Id))?.Id ?? "";
        var picker = new ComboBox
        {
            Header = "Folder", ItemsSource = folders, HorizontalAlignment = HorizontalAlignment.Stretch,
            SelectedItem = folders.FirstOrDefault(folder => folder.Value == original), MinWidth = 320,
        };
        if (await Dialogs.Create($"Move “{playlist.Name}”", picker, "Move").ShowAsync() != ContentDialogResult.Primary ||
            picker.SelectedItem is not Choice<string> selected || selected.Value == original) return;
        var move = new MovePlaylistRequest { PlaylistId = playlist.Id };
        if (selected.Value.Length > 0) move.FolderId = selected.Value;
        await Session.Try(token => Session.Daemon.Api.MovePlaylistAsync(move, cancellationToken: token).ResponseAsync);
        await Session.RefreshPlaylistsAsync();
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
        var title = new TextBox { Header = "Title", Text = track.Title };
        var artist = new TextBox { Header = "Artist", Text = track.Artist };
        var album = new TextBox { Header = "Album", Text = track.Album };
        var number = NumberField("Track", track.HasTrackNumber ? track.TrackNumber : null);
        var disc = NumberField("Disc", track.HasDiscNumber ? track.DiscNumber : null);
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
            Background = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["CardBackgroundFillColorSecondaryBrush"],
        };
        var coverNote = new TextBlock { Text = track.Artwork is null ? "No cover" : "Current cover", Opacity = .7 };
        var choose = new Button { Content = "Choose image…" };
        var remove = new Button { Content = "Remove", IsEnabled = track.Artwork is not null };
        StorageFile? file = null;
        var removeCover = false;
        choose.Click += async (_, _) =>
        {
            try
            {
                if (await Dialogs.PickImageAsync() is not { } selected) return;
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
            catch (System.Runtime.InteropServices.COMException error)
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
            coverNote.Text = removeCover ? "The cover will be removed" : "No cover";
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
        var saved = await Dialogs.EditAsync("Edit info", body, async token =>
        {
            if (!ValidNumber(number.Value) || !ValidNumber(disc.Value)) return "Track and disc numbers must be whole numbers.";
            var patch = new TrackMetadataPatch { Key = track.Key };
            if (title.Text != track.Title) patch.Title = title.Text;
            if (artist.Text != track.Artist) patch.Artist = artist.Text;
            if (album.Text != track.Album) patch.Album = album.Text;
            if (double.IsNaN(number.Value)) patch.UnsetTrackNumber = track.HasTrackNumber;
            else if (!track.HasTrackNumber || number.Value != track.TrackNumber) patch.TrackNumber = (uint)number.Value;
            if (double.IsNaN(disc.Value)) patch.UnsetDiscNumber = track.HasDiscNumber;
            else if (!track.HasDiscNumber || disc.Value != track.DiscNumber) patch.DiscNumber = (uint)disc.Value;
            if (file is { } selected)
            {
                try
                {
                    using var stream = await selected.OpenStreamForReadAsync();
                    if (stream.Length is 0 or > 32 * 1024 * 1024) return "Choose an image no larger than 32 MB.";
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
        if (saved && (file is not null || removeCover)) Art.Clear();
    }

    private static NumberBox NumberField(string label, uint? value) => new()
    {
        Header = label, Minimum = 0, Maximum = uint.MaxValue, Value = value is uint number ? number : double.NaN,
        SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Compact,
    };

    private static bool ValidNumber(double value) =>
        double.IsNaN(value) || value >= 0 && value <= uint.MaxValue && value == Math.Truncate(value);
}

internal static class Tiles
{
    public static Tile Album(AlbumInfo album) => new()
    {
        Title = album.Title,
        Subtitle = Format.Join(album.Artist, album.Year > 0 ? album.Year.ToString() : null),
        ArtKey = Art.For(album),
        Glyph = "",
        Value = album,
        Open = () => Session.Navigate(typeof(Pages.DetailPage), new Detail.Album(album.Id, album)),
        Play = () => Session.Daemon.Play(new QueueContext { Album = new QueueContext.Types.Id { Id_ = album.Id } }),
        Menu = menu =>
        {
            var context = new QueueContext { Album = new QueueContext.Types.Id { Id_ = album.Id } };
            Actions.Add(menu, "Play", "", () => Session.Daemon.Play(context));
            Actions.Add(menu, "Play next", "", () => Session.Daemon.ChangeQueue(context, QueueMode.PlayNext));
            Actions.Add(menu, "Add to queue", "", () => Session.Daemon.ChangeQueue(context, QueueMode.Append));
            if (Session.Capabilities.AlbumRadio)
                Actions.Add(menu, "Start album radio", "", () => Session.Daemon.Play(new QueueContext
                {
                    AlbumRadio = new QueueContext.Types.Id { Id_ = album.Id },
                }));
            if (album.HasArtistKey)
            {
                Actions.Separate(menu);
                Actions.Add(menu, "Go to artist", "", () => Session.Navigate(typeof(Pages.ArtistPage),
                    new ArtistInfo { Key = album.ArtistKey, Name = album.Artist }));
            }
        },
    };

    public static Tile Artist(ArtistInfo artist) => new()
    {
        Title = artist.Name,
        Subtitle = artist.AlbumCount > 0 ? Format.Count(artist.AlbumCount, "album") : artist.TrackCount > 0 ? Format.Count(artist.TrackCount, "song") : "",
        ArtKey = artist.Artwork is null ? null : Art.For(artist),
        Glyph = "",
        Round = true,
        Value = artist,
        Open = () => Session.Navigate(typeof(Pages.ArtistPage), artist),
        Play = artist.Key.Length > 0 ? () => Session.Daemon.Play(new QueueContext { ArtistKey = artist.Key }) : null,
        Menu = menu =>
        {
            if (artist.Key.Length == 0) return;
            Actions.Add(menu, "Play", "", () => Session.Daemon.Play(new QueueContext { ArtistKey = artist.Key }));
            Actions.Add(menu, "Add to queue", "", () => Session.Daemon.ChangeQueue(new QueueContext { ArtistKey = artist.Key }, QueueMode.Append));
            if (Session.Capabilities.ArtistRadio)
                Actions.Add(menu, "Start artist radio", "", () => Session.Daemon.Play(new QueueContext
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
        Glyph = "",
        Value = playlist,
        Open = () => Session.Navigate(typeof(Pages.DetailPage), new Detail.Playlist(playlist.Id)),
        Play = () => Session.Daemon.Play(new QueueContext { Playlist = new QueueContext.Types.Id { Id_ = playlist.Id } }),
        Menu = menu => Actions.PlaylistMenu(menu, playlist),
    };

    public static Tile Folder(PlaylistFolderInfo folder) => new()
    {
        Title = folder.Name,
        Subtitle = Format.Count(folder.PlaylistIds.Count, "playlist"),
        Glyph = "",
        Value = folder,
        Open = () => Session.Navigate(typeof(Pages.PlaylistsPage), folder.Id),
        Menu = menu =>
        {
            if (!Session.CanEditPlaylists) return;
            Actions.Add(menu, "Rename…", "", async () =>
            {
                var name = await Dialogs.AskNameAsync("Rename folder", "Folder name", folder.Name, "Rename");
                if (name is null) return;
                await Session.Try(token => Session.Daemon.Api.RenamePlaylistFolderAsync(
                    new RenamePlaylistFolderRequest { Id = folder.Id, Name = name }, cancellationToken: token).ResponseAsync);
                await Session.RefreshPlaylistsAsync();
            });
            Actions.Add(menu, "Delete", "", async () =>
            {
                if (!await Dialogs.ConfirmAsync($"Delete “{folder.Name}”?", "Its playlists go back to the main list.", "Delete")) return;
                await Session.Try(token => Session.Daemon.Api.DeletePlaylistFolderAsync(
                    new PlaylistFolderId { Id = folder.Id }, cancellationToken: token).ResponseAsync);
                await Session.RefreshPlaylistsAsync();
            });
        },
    };

    public static Tile Catalog(CatalogItem item)
    {
        if (item.Track is { } track)
            return new Tile
            {
                Title = track.Title, Subtitle = track.Artist, ArtKey = Art.For(track), Value = item,
                Open = () => Session.Daemon.Play(new QueueContext { Tracks = new QueueContext.Types.TrackKeys { Keys = { track.Key } } }),
                Play = () => Session.Daemon.Play(new QueueContext { Tracks = new QueueContext.Types.TrackKeys { Keys = { track.Key } } }),
            };
        return new Tile
        {
            Title = item.Title,
            Subtitle = item.Subtitle ?? "",
            ArtKey = Art.For(item),
            Round = item.Kind == CatalogItemKind.CatalogItemArtist,
            Glyph = item.Kind switch
            {
                CatalogItemKind.CatalogItemArtist => "",
                CatalogItemKind.CatalogItemPlaylist => "",
                CatalogItemKind.CatalogItemAlbum => "",
                CatalogItemKind.CatalogItemPodcast => "",
                _ => "",
            },
            Value = item,
            Open = () => Session.Navigate(typeof(Pages.DetailPage), new Detail.Catalog(item.Kind, item.Id, item.Title)),
        };
    }

    public static Tile Station(RadioStationInfo station, Action<RadioStationInfo, RadioStreamInfo> play, Action<MenuFlyout> menu) => new()
    {
        Title = station.Name,
        Subtitle = station.Description.Length > 0 ? WireText.Key(station.Description) : string.Join(", ", station.Tags.Take(3)),
        ArtKey = Art.For(station),
        Glyph = "",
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
        Glyph = "",
        Wash = Washes[(int)((uint)genre.Aggregate(17, (hash, letter) => hash * 31 + char.ToLowerInvariant(letter)) % Washes.Length)],
        Value = genre,
        Open = () => Session.Navigate(typeof(Pages.DetailPage), new Detail.Genre(genre)),
        Play = () => Session.Daemon.Play(new QueueContext { Genre = new QueueContext.Types.Name { Name_ = genre } }),
    };
}
