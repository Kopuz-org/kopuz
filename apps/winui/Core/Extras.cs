using Google.Protobuf;
using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

/// <summary>
/// The smaller GPUI features: refreshing mixes and artwork, folder browsing on a server, community themes, album uploads,
/// adding to a Jam, Hub sign-in with Google, Apple or Facebook, and opening kopuz:// listen links.
/// </summary>
internal static class Extras
{
    // ---- Refreshing ----

    public static async Task RefreshForYouAsync()
    {
        if (await Session.Try(token => Session.Daemon.Api.RefreshForYouAsync(new RefreshForYouRequest(), cancellationToken: token).ResponseAsync))
            Session.Notify("New mix ready.");
    }

    public static async Task RefreshDiscoverAsync()
    {
        if (await Session.Try(token => Session.Daemon.Api.RefreshDiscoverRowsAsync(new RefreshDiscoverRowsRequest(), cancellationToken: token).ResponseAsync))
            Session.Notify("Discover refreshed.");
    }

    /// <summary>Fetches the artist's picture again from the artwork providers.</summary>
    public static async Task RefreshArtistArtworkAsync(string key)
    {
        if (!await Session.Try(token => Session.Daemon.Api.RefreshArtistArtworkAsync(new RefreshArtistArtworkRequest { Keys = { key } }, cancellationToken: token).ResponseAsync)) return;
        Art.Clear();
        Session.Notify("Looking for new artwork…");
    }

    // ---- Folders on a server ----

    /// <summary>Walks a source's own folders, as it sees them, and returns the one picked.</summary>
    public static async Task<string?> BrowseSourceFolderAsync(SourceInfo source, string start = "")
    {
        var path = start;
        var where = new TextBlock { TextWrapping = TextWrapping.Wrap, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"] };
        var list = new ListView { SelectionMode = ListViewSelectionMode.None, IsItemClickEnabled = true, MaxHeight = 340, MinWidth = 420 };
        var up = new Button { Content = new FontIcon { Glyph = "", FontSize = 14 } };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(up, "Up one folder");
        var status = new TextBlock { Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") };
        var generation = 0;
        async Task Open(string target)
        {
            var mine = ++generation;
            status.Text = "Loading…";
            list.ItemsSource = null;
            try
            {
                var folders = await Session.Daemon.Api.BrowseSourceAsync(new BrowseSourceRequest { Id = source.Id, Path = target }, cancellationToken: Session.Lifetime);
                if (mine != generation) return;
                path = target;
                where.Text = path.Length == 0 ? source.Name : path;
                list.ItemsSource = folders.Entries.Select(entry => new Choice<SourceFolderEntry>(entry.Name, entry)).ToList();
                status.Text = folders.Entries.Count == 0 ? "No folders inside." : "";
                up.IsEnabled = path.Length > 0;
            }
            catch (RpcException error)
            {
                if (mine == generation) status.Text = error.Status.Detail;
            }
        }
        list.ItemClick += (_, args) => { if (args.ClickedItem is Choice<SourceFolderEntry> chosen) _ = Open(chosen.Value.Path); };
        up.Click += (_, _) =>
        {
            var trimmed = path.TrimEnd('/', '\\');
            var cut = trimmed.LastIndexOfAny(['/', '\\']);
            _ = Open(cut <= 0 ? "" : trimmed[..cut]);
        };
        var top = new Grid { ColumnSpacing = 8 };
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition());
        top.Children.Add(up);
        Grid.SetColumn(where, 1);
        where.VerticalAlignment = VerticalAlignment.Center;
        top.Children.Add(where);
        var body = new StackPanel { Spacing = 10, Children = { top, list, status } };
        var dialog = Dialogs.Create($"Choose a folder on {source.Name}", body, "Use this folder");
        _ = Open(path);
        return await dialog.ShowAsync() == ContentDialogResult.Primary && path.Length > 0 ? path : null;
    }

    // ---- Community themes ----

    /// <summary>The shared theme catalog; picking one adds it to your themes and uses it.</summary>
    public static async Task BrowseCommunityThemesAsync(Action changed)
    {
        ThemeCatalog catalog;
        try { catalog = await Session.Daemon.Api.GetCommunityThemesAsync(new GetCommunityThemesRequest(), cancellationToken: Session.Lifetime); }
        catch (RpcException error)
        {
            Session.Error(error);
            return;
        }
        if (catalog.HasMarketplaceError && catalog.Themes.Count == 0)
        {
            Session.Notify($"Couldn't reach the community themes: {catalog.MarketplaceError}", InfoBarSeverity.Warning);
            return;
        }
        var list = new StackPanel { Spacing = 6, MinWidth = 440 };
        foreach (var theme in catalog.Themes)
        {
            var row = new Grid { ColumnSpacing = 12, Padding = new Thickness(0, 6, 0, 6) };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            row.ColumnDefinitions.Add(new ColumnDefinition());
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var swatches = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 3, VerticalAlignment = VerticalAlignment.Center };
            foreach (var key in new[] { "bg", "surface", "accent", "text" })
                if (theme.Vars.TryGetValue(key, out var hex))
                    swatches.Children.Add(new Border
                    {
                        Width = 16, Height = 16, CornerRadius = new CornerRadius(8), BorderThickness = new Thickness(1),
                        BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush"),
                        Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Palette.Parse(hex)),
                    });
            row.Children.Add(swatches);
            var text = new StackPanel { Spacing = 1 };
            text.Children.Add(new TextBlock { Text = theme.Name, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
            text.Children.Add(new TextBlock
            {
                Text = Format.Join(theme.Author.Length > 0 ? $"by {theme.Author}" : null, theme.Description), TextWrapping = TextWrapping.Wrap,
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
            });
            Grid.SetColumn(text, 1);
            row.Children.Add(text);
            var use = new Button { Content = "Use", VerticalAlignment = VerticalAlignment.Center };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(use, $"Use {theme.Name}");
            use.Click += async (_, _) =>
            {
                var custom = new CustomTheme { Name = theme.Name };
                foreach (var (part, value) in theme.Vars) custom.Vars[part] = value;
                var key = $"community-{theme.Id}";
                if (await Pages.SettingsPage.ApplyAsync(new ConfigEdit { CustomThemes = new CustomThemeOp { Put = new PutCustomTheme { Name = key, Theme = custom } } })
                    && await Pages.SettingsPage.ApplyAsync(new ConfigEdit { Theme = key }))
                {
                    await Session.RefreshConfigAsync();
                    Session.Notify($"Using {theme.Name}.", InfoBarSeverity.Success);
                    changed();
                }
            };
            Grid.SetColumn(use, 2);
            row.Children.Add(use);
            list.Children.Add(row);
        }
        if (catalog.Themes.Count == 0) list.Children.Add(new TextBlock { Text = "No community themes yet." });
        var dialog = Dialogs.Create("Community themes", new ScrollViewer { Content = list, MaxHeight = 480, Padding = new Thickness(0, 0, 16, 0) }, "");
        dialog.CloseButtonText = "Done";
        await dialog.ShowAsync();
    }

    /// <summary>Shares one of your themes with everyone, after asking for a credit and a line about it.</summary>
    public static async Task SubmitThemeAsync(CustomTheme theme)
    {
        var author = new TextBox { Header = "Your name", PlaceholderText = "Shown as the theme's author" };
        var description = new TextBox { Header = "Description", PlaceholderText = "Optional", AcceptsReturn = false };
        var body = new StackPanel { Spacing = 12, MinWidth = 380, Children =
        {
            new TextBlock { Text = $"“{theme.Name}” will be listed in the community themes for anyone to use.", TextWrapping = TextWrapping.Wrap },
            author, description,
        } };
        if (!await Dialogs.EditAsync("Share theme", body, async token =>
            {
                if (author.Text.Trim().Length == 0) return "Enter a name to credit.";
                var submission = new ThemeSubmission { Name = theme.Name, Author = author.Text.Trim(), Description = description.Text.Trim() };
                foreach (var (part, value) in theme.Vars) submission.Vars[part] = value;
                await Session.Daemon.Api.SubmitCommunityThemeAsync(submission, cancellationToken: token);
                return null;
            }, "Share")) return;
        Session.Notify($"Shared {theme.Name}. Thanks!", InfoBarSeverity.Success);
    }

    // ---- Album uploads ----

    /// <summary>Uploads picked files as one album, under a title and artist the user gives.</summary>
    public static async Task UploadAlbumAsync(SourceInfo source)
    {
        var picker = new Windows.Storage.Pickers.FileOpenPicker { SuggestedStartLocation = Windows.Storage.Pickers.PickerLocationId.MusicLibrary };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(Session.Window));
        foreach (var extension in new[] { ".mp3", ".flac", ".m4a", ".ogg", ".opus", ".wav", ".aac", ".wma" }) picker.FileTypeFilter.Add(extension);
        var files = await picker.PickMultipleFilesAsync();
        if (files.Count == 0) return;
        var title = new TextBox { Header = "Album title", Text = Path.GetFileName(Path.GetDirectoryName(files[0].Path)) ?? "" };
        var artist = new TextBox { Header = "Artist", PlaceholderText = "Optional" };
        var body = new StackPanel { Spacing = 12, MinWidth = 360, Children = { new TextBlock { Text = Format.Count(files.Count, "file") }, title, artist } };
        if (await Dialogs.Create($"Upload an album to {source.Name}", body, "Upload").ShowAsync() != ContentDialogResult.Primary) return;
        if (title.Text.Trim().Length == 0)
        {
            Session.Notify("An album needs a title.", InfoBarSeverity.Warning);
            return;
        }
        Session.Notify($"Uploading {title.Text.Trim()}…");
        try
        {
            using var call = Session.Daemon.Api.UploadAlbum(cancellationToken: Session.Lifetime);
            var buffer = new byte[256 * 1024];
            foreach (var file in files)
            {
                using var stream = await file.OpenStreamForReadAsync();
                var first = true;
                int read;
                while ((read = await stream.ReadAsync(buffer)) > 0)
                {
                    var chunk = new AlbumUploadChunk { Content = ByteString.CopyFrom(buffer, 0, read) };
                    if (first)
                    {
                        chunk.SourceId = source.Id;
                        chunk.Title = title.Text.Trim();
                        if (artist.Text.Trim().Length > 0) chunk.Artist = artist.Text.Trim();
                        chunk.Filename = file.Name;
                        chunk.TotalBytes = (ulong)stream.Length;
                        first = false;
                    }
                    await call.RequestStream.WriteAsync(chunk);
                }
            }
            await call.RequestStream.CompleteAsync();
            await call.ResponseAsync;
            Session.Notify($"Uploaded {title.Text.Trim()}.", InfoBarSeverity.Success);
        }
        catch (Exception error) when (error is RpcException or IOException or UnauthorizedAccessException)
        {
            Session.Notify($"Upload failed: {(error is RpcException rpc ? rpc.Status.Detail : error.Message)}", InfoBarSeverity.Error);
        }
    }

    // ---- Jam ----

    /// <summary>Whether a Jam is going, as last asked; menus offer adding to it while it is.</summary>
    public static bool InJam { get; private set; }

    public static async Task RefreshJamAsync()
    {
        try
        {
            var jam = await Session.Daemon.Api.GetJamStatusAsync(new GetJamStatusRequest(), cancellationToken: Session.Lifetime);
            InJam = jam.Active is not null;
        }
        catch (RpcException)
        {
            InJam = false;
        }
    }

    public static void AddJamItems(MenuFlyout menu, IReadOnlyList<string> keys)
    {
        _ = RefreshJamAsync();
        if (!InJam || keys.Count == 0) return;
        Actions.Add(menu, "Add to Jam", "", () => _ = AddToJamAsync(keys, next: false));
        Actions.Add(menu, "Play next in Jam", "", () => _ = AddToJamAsync(keys, next: true));
    }

    private static async Task AddToJamAsync(IReadOnlyList<string> keys, bool next)
    {
        if (await Session.Try(token => Session.Daemon.Api.JamEnqueueAsync(new JamEnqueueRequest { TrackKeys = { keys }, PlayNext = next }, cancellationToken: token).ResponseAsync))
            Session.Notify(keys.Count == 1 ? "Added to the Jam." : $"Added {keys.Count} songs to the Jam.");
    }

    // ---- Hub ----

    /// <summary>Signs in to Kopuz Hub with an outside account; kopuzd runs the browser part.</summary>
    public static async Task<bool> HubOAuthAsync(HubOauthProvider provider, string name)
    {
        Session.Notify($"Finish signing in with {name} in your browser…");
        return await Session.Try(token => Session.Daemon.Api.HubOauthLoginAsync(new HubOauthLoginRequest { Provider = provider }, cancellationToken: token).ResponseAsync);
    }

    // ---- Listen links ----

    /// <summary>A link Kopuz was started with, opened once kopuzd answers.</summary>
    public static string? PendingLink { get; set; }

    public static bool IsListenLink(string? text) =>
        text is not null && (text.StartsWith("kopuz://", StringComparison.OrdinalIgnoreCase)
            || text.Contains("kopuz.moe/l/", StringComparison.OrdinalIgnoreCase) || text.Contains("/listen/", StringComparison.OrdinalIgnoreCase));

    public static async Task OpenListenLinkAsync(string link)
    {
        if (await Session.Try(token => Session.Daemon.Api.OpenListenLinkAsync(new OpenListenLinkRequest { Link = link.Trim() }, cancellationToken: token).ResponseAsync))
            Session.Notify("Opening the shared song…");
    }

    /// <summary>Asks for a link someone shared, with the clipboard's text filled in when it looks like one.</summary>
    public static async Task AskListenLinkAsync()
    {
        var box = new TextBox { Header = "Kopuz link", PlaceholderText = "kopuz://…", MinWidth = 420 };
        try
        {
            var clip = Windows.ApplicationModel.DataTransfer.Clipboard.GetContent();
            if (clip.Contains(Windows.ApplicationModel.DataTransfer.StandardDataFormats.Text) && await clip.GetTextAsync() is var text && IsListenLink(text))
                box.Text = text.Trim();
        }
        catch (Exception error) when (error is System.Runtime.InteropServices.COMException or UnauthorizedAccessException)
        {
        }
        if (await Dialogs.Create("Open a shared link", new StackPanel { Children = { box } }, "Open").ShowAsync() == ContentDialogResult.Primary
            && box.Text.Trim().Length > 0)
            await OpenListenLinkAsync(box.Text);
    }
}
