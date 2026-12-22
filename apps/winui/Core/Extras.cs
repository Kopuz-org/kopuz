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
        if (!await Session.Try(token => Session.Daemon.Api.RefreshArtistArtworkAsync(new RefreshArtistArtworkRequest { Keys = { key }, Force = true }, cancellationToken: token).ResponseAsync)) return;
        Art.Clear($"artist:{key}");
        Session.Notify("Looking for new artwork…");
    }

    // ---- Folders on a server ----

    internal sealed class SourceFolderBrowser
    {
        private readonly SourceInfo _source;
        private readonly TextBlock _where = new() { TextWrapping = TextWrapping.Wrap, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"] };
        private readonly ListView _list = new() { SelectionMode = ListViewSelectionMode.None, IsItemClickEnabled = true, MaxHeight = 340, MinWidth = 420 };
        private readonly Button _up = new() { Content = new FontIcon { Glyph = "\uE74A", FontSize = 14 } };
        private readonly ProgressRing _ring = new() { Width = 16, Height = 16, IsActive = false, Visibility = Visibility.Collapsed };
        private readonly TextBlock _status = new() { Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") };
        private int _generation;

        public string Path { get; private set; } = "";
        public bool Loading { get; private set; }
        public bool HasError { get; private set; }
        public event Action? StateChanged;
        public FrameworkElement View { get; }

        public SourceFolderBrowser(SourceInfo source, string start = "")
        {
            _source = source;
            Path = start;
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_up, WireText.T("Up one folder"));
            _list.ItemClick += (_, args) => { if (args.ClickedItem is Choice<SourceFolderEntry> chosen) _ = Open(chosen.Value.Path); };
            _up.Click += (_, _) =>
            {
                var trimmed = Path.TrimEnd('/', '\\');
                var cut = trimmed.LastIndexOfAny(['/', '\\']);
                _ = Open(cut <= 0 ? "" : trimmed[..cut]);
            };
            var top = new Grid { ColumnSpacing = 8 };
            top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            top.ColumnDefinitions.Add(new ColumnDefinition());
            top.Children.Add(_up);
            Grid.SetColumn(_where, 1);
            _where.VerticalAlignment = VerticalAlignment.Center;
            top.Children.Add(_where);
            var statusRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { _ring, _status } };
            View = new StackPanel { Spacing = 10, Children = { top, _list, statusRow } };
            _ = Open(start);
        }

        private async Task Open(string target)
        {
            var mine = ++_generation;
            Loading = true;
            HasError = false;
            _ring.IsActive = true;
            _ring.Visibility = Visibility.Visible;
            StateChanged?.Invoke();
            _status.Text = WireText.T("Loading…");
            _list.ItemsSource = null;
            try
            {
                var folders = await Session.Daemon.Api.BrowseSourceAsync(new BrowseSourceRequest { Id = _source.Id, Path = target }, cancellationToken: Session.Lifetime);
                if (mine != _generation) return;
                Path = target;
                Loading = false;
                _ring.IsActive = false;
                _ring.Visibility = Visibility.Collapsed;
                _where.Text = Path.Length == 0 ? $"{_source.Name} (/)" : Path;
                _list.ItemsSource = folders.Entries.Select(entry => new Choice<SourceFolderEntry>(entry.Name, entry)).ToList();
                _status.Text = folders.Entries.Count == 0 ? WireText.T("No folders inside.") : "";
                _up.IsEnabled = Path.Length > 0;
                StateChanged?.Invoke();
            }
            catch (RpcException error)
            {
                if (mine == _generation)
                {
                    Loading = false;
                    HasError = true;
                    _ring.IsActive = false;
                    _ring.Visibility = Visibility.Collapsed;
                    _status.Text = Session.DescribeError(error);
                    StateChanged?.Invoke();
                }
            }
            catch (OperationCanceledException)
            {
                if (mine == _generation)
                {
                    Loading = false;
                    _ring.IsActive = false;
                    _ring.Visibility = Visibility.Collapsed;
                }
            }
        }
    }

    public static async Task<string?> BrowseSourceFolderAsync(SourceInfo source, string start = "")
    {
        var browser = new SourceFolderBrowser(source, start);
        var dialog = Dialogs.Create($"Choose a folder on {source.Name}", browser.View, "Use this folder");
        void SyncAccept() => dialog.IsPrimaryButtonEnabled = !browser.Loading && !browser.HasError;
        browser.StateChanged += SyncAccept;
        SyncAccept();
        try
        {
            if (await Dialogs.ShowAsync(dialog) != ContentDialogResult.Primary || browser.Loading || browser.HasError) return null;
            return browser.Path.Length == 0 ? "/" : browser.Path;
        }
        finally
        {
            browser.StateChanged -= SyncAccept;
        }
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
            text.Children.Add(UiText.Skip(new TextBlock { Text = theme.Name, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold }));
            text.Children.Add(UiText.Skip(new TextBlock
            {
                Text = Format.Join(theme.Author.Length > 0 ? WireText.F("by { $author }", theme.Author) : null, theme.Description), TextWrapping = TextWrapping.Wrap,
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
            }));
            Grid.SetColumn(text, 1);
            row.Children.Add(text);
            var use = new Button { Content = WireText.T("Use"), VerticalAlignment = VerticalAlignment.Center };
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
        if (catalog.Themes.Count == 0) list.Children.Add(new TextBlock { Text = WireText.T("No community themes yet.") });
        var dialog = Dialogs.Create("Community themes", new ScrollViewer { Content = list, MaxHeight = 480, Padding = new Thickness(0, 0, 16, 0) }, "");
        dialog.CloseButtonText = WireText.T("Done");
        await Dialogs.ShowAsync(dialog);
    }

    /// <summary>Shares one of your themes with everyone, after asking for a credit and a line about it.</summary>
    public static async Task SubmitThemeAsync(CustomTheme theme)
    {
        var author = new TextBox { Header = WireText.T("Your name"), PlaceholderText = WireText.T("Shown as the theme's author") };
        var description = new TextBox { Header = WireText.T("Description"), PlaceholderText = WireText.T("Optional"), AcceptsReturn = false };
        var body = new StackPanel
        {
            Spacing = 12, MinWidth = 380,
            Children =
            {
                new TextBlock { Text = $"“{theme.Name}” will be listed in the community themes for anyone to use.", TextWrapping = TextWrapping.Wrap },
                author, description,
            },
        };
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
        var files = await Dialogs.PickFilesAsync(".mp3", ".flac", ".m4a", ".ogg", ".opus", ".wav", ".aac", ".wma");
        if (files is null || files.Count == 0) return;
        var title = new TextBox { Header = WireText.T("Album title"), Text = Path.GetFileName(Path.GetDirectoryName(files[0].Path)) ?? "" };
        var artist = new TextBox { Header = WireText.T("Artist"), PlaceholderText = WireText.T("Optional") };
        var body = new StackPanel { Spacing = 12, MinWidth = 360, Children = { new TextBlock { Text = Format.Count(files.Count, "file") }, title, artist } };
        if (await Dialogs.ShowAsync(Dialogs.Create($"Upload an album to {source.Name}", body, "Upload")) != ContentDialogResult.Primary) return;
        if (title.Text.Trim().Length == 0)
        {
            Session.Notify("An album needs a title.", InfoBarSeverity.Warning);
            return;
        }
        using var uploadCts = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
        var settled = false;
        Session.Notify($"Uploading {title.Text.Trim()}…", InfoBarSeverity.Informational, "Cancel", () =>
        {
            if (settled) return;
            try { uploadCts.Cancel(); }
            catch (ObjectDisposedException) { }
        }, persistent: true);
        try
        {
            var sizes = new List<ulong>(files.Count);
            foreach (var file in files) sizes.Add((await file.GetBasicPropertiesAsync()).Size);
            var combined = (ulong)sizes.Sum(size => (decimal)size);
            using var call = Session.Daemon.Api.UploadAlbum(cancellationToken: uploadCts.Token);
            var header = new AlbumUploadChunk { SourceId = source.Id, Title = title.Text.Trim(), TotalBytes = combined };
            if (artist.Text.Trim().Length > 0) header.Artist = artist.Text.Trim();
            await call.RequestStream.WriteAsync(header, uploadCts.Token);
            var buffer = new byte[256 * 1024];
            for (var index = 0; index < files.Count; index++)
            {
                var file = files[index];
                using var stream = await file.OpenStreamForReadAsync();
                await call.RequestStream.WriteAsync(new AlbumUploadChunk { Filename = file.Name, TotalBytes = sizes[index] }, uploadCts.Token);
                int read;
                while ((read = await stream.ReadAsync(buffer, uploadCts.Token)) > 0)
                    await call.RequestStream.WriteAsync(new AlbumUploadChunk { Content = ByteString.CopyFrom(buffer, 0, read) }, uploadCts.Token);
            }
            await call.RequestStream.CompleteAsync();
            await call.ResponseAsync;
            settled = true;
            Session.Notify($"Uploaded {title.Text.Trim()} ({Format.Count(files.Count, "file")}).", InfoBarSeverity.Success);
        }
        catch (OperationCanceledException)
        {
            settled = true;
            Session.Notify("Upload cancelled.", InfoBarSeverity.Informational);
        }
        catch (Exception error) when (error is RpcException or IOException or UnauthorizedAccessException)
        {
            settled = true;
            Session.Notify($"Upload failed: {(error is RpcException rpc ? Session.DescribeError(rpc) : error.Message)}", InfoBarSeverity.Error);
        }
        finally
        {
            settled = true;
        }
    }

    // ---- Jam ----

    /// <summary>Whether a Jam is going, as last asked; menus offer adding to it while it is.</summary>
    public static bool InJam { get; private set; }

    public static void SetJamActive(bool active) => InJam = active;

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
        if (!InJam || keys.Count == 0) return;
        Actions.Add(menu, "Add to Jam", "\uE902", () => _ = AddToJamAsync(keys, next: false));
        Actions.Add(menu, "Play next in Jam", "\uE902", () => _ = AddToJamAsync(keys, next: true));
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

    private static readonly object LinksLock = new();
    private static readonly Queue<string> PendingLinks = new();

    public static void QueueListenLink(string? link)
    {
        if (string.IsNullOrWhiteSpace(link)) return;
        lock (LinksLock) PendingLinks.Enqueue(link.Trim());
    }

    private static readonly SemaphoreSlim LinkDrain = new(1, 1);

    public static async Task DrainListenLinksAsync()
    {
        await LinkDrain.WaitAsync();
        try { await DrainPendingLinksAsync(); }
        finally { LinkDrain.Release(); }
    }

    private static async Task DrainPendingLinksAsync()
    {
        while (true)
        {
            string link;
            lock (LinksLock)
            {
                if (PendingLinks.Count == 0) return;
                link = PendingLinks.Peek();
            }
            if (!Session.Daemon.Connected) return;
            try
            {
                await Session.Daemon.Api.OpenListenLinkAsync(new OpenListenLinkRequest { Link = link }, cancellationToken: Session.Lifetime);
                lock (LinksLock)
                {
                    if (PendingLinks.Count > 0 && PendingLinks.Peek() == link) PendingLinks.Dequeue();
                }
            }
            catch (RpcException error) when (error.StatusCode is StatusCode.Unavailable or StatusCode.DeadlineExceeded or StatusCode.Cancelled || !Session.Daemon.Connected)
            {
                // Transient transport error: keep the link queued so reconnect retries it.
                return;
            }
            catch (RpcException error)
            {
                Session.Error(error);
                lock (LinksLock)
                {
                    if (PendingLinks.Count > 0 && PendingLinks.Peek() == link) PendingLinks.Dequeue();
                }
                return;
            }
        }
    }

    public static bool IsListenLink(string? text) =>
        text is not null && (text.StartsWith("kopuz://", StringComparison.OrdinalIgnoreCase)
            || text.Contains("kopuz.moe/j#", StringComparison.OrdinalIgnoreCase)
            || text.Contains("kopuz.moe/jam/", StringComparison.OrdinalIgnoreCase)
            || text.Contains("kopuz.moe/l/", StringComparison.OrdinalIgnoreCase)
            || text.Contains("/listen/", StringComparison.OrdinalIgnoreCase));

    public static async Task OpenListenLinkAsync(string link)
    {
        QueueListenLink(link);
        await DrainListenLinksAsync();
    }

    /// <summary>Asks for a link someone shared, with the clipboard's text filled in when it looks like one.</summary>
    public static async Task AskListenLinkAsync()
    {
        var box = new TextBox { Header = WireText.T("Kopuz link"), PlaceholderText = "kopuz://…", MinWidth = 420 };
        try
        {
            var clip = Windows.ApplicationModel.DataTransfer.Clipboard.GetContent();
            if (clip.Contains(Windows.ApplicationModel.DataTransfer.StandardDataFormats.Text) && await clip.GetTextAsync() is var text && IsListenLink(text))
                box.Text = text.Trim();
        }
        catch (Exception error) when (error is System.Runtime.InteropServices.COMException or UnauthorizedAccessException)
        {
        }
        if (await Dialogs.ShowAsync(Dialogs.Create("Open a shared link", new StackPanel { Children = { box } }, "Open")) == ContentDialogResult.Primary
            && box.Text.Trim().Length > 0)
            await OpenListenLinkAsync(box.Text);
    }
}
