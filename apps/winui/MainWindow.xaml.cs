using System.ComponentModel;
using System.Runtime.InteropServices.WindowsRuntime;
using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics;
using Windows.Storage.Streams;
using Page = Kopuz.V1.Page;

namespace Kopuz;

public sealed partial class MainWindow : Window
{
    private const uint PageSize = 100;
    private readonly CancellationTokenSource _lifetime = new();
    private readonly Stack<Route> _back = new();
    private readonly Stack<Route> _forward = new();
    private readonly DispatcherQueueTimer _clock;
    private readonly DispatcherQueueTimer _seek;
    private readonly DispatcherQueueTimer _volume;
    private readonly DispatcherQueueTimer _catalogRefresh;
    private readonly Dictionary<string, Button> _navigation;
    private readonly List<MusicRow> _rows = [];
    private readonly Dictionary<Image, CancellationTokenSource> _albumCovers = new();
    private Route _route = new("Home");
    private CancellationTokenSource? _pageLoad;
    private CancellationTokenSource? _queueLoad;
    private CancellationTokenSource? _coverLoad;
    private uint _offset;
    private bool _changingSliders;
    private bool _ready;
    private string? _trackKey;
    private SourceInfo? _source;

    public Daemon Daemon { get; }

    public MainWindow()
    {
        Daemon = new Daemon(DispatcherQueue);
        _clock = Timer(250, UpdatePosition, repeat: true);
        _seek = Timer(220, () => Daemon.Seek((ulong)SeekBar.Value));
        _volume = Timer(160, () => Daemon.SetVolume((float)(VolumeSlider.Value / 100)));
        _catalogRefresh = Timer(200, () => _ = RefreshCatalogAsync());

        InitializeComponent();
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Kopuz.ico"));
        AppWindow.Resize(new SizeInt32(1240, 800));
        _navigation = new()
        {
            ["Home"] = HomeButton, ["Library"] = LibraryButton, ["Discover"] = DiscoverButton,
            ["Radio"] = RadioButton, ["Favorites"] = FavoritesButton,
        };
        _ready = true;
        var savedAppearance = ReadAppearance();
        ApplyAppearance(savedAppearance ?? Appearance.Windows);
        if (!savedAppearance.HasValue)
        {
            OpenSetup(firstLaunch: true);
        }
        UpdateNavigation();
        ShowConnection();
        UpdatePlayer();
        Daemon.PropertyChanged += OnDaemonChanged;
        Daemon.StateChanged += UpdatePlayer;
        Daemon.CatalogChanged += () => Restart(_catalogRefresh);
        Daemon.QueueChanged += () => _ = RefreshQueueAsync();
        Closed += OnClosed;
        _clock.Start();
        Daemon.Start();
    }

    private DispatcherQueueTimer Timer(int milliseconds, Action action, bool repeat = false)
    {
        var timer = DispatcherQueue.CreateTimer();
        timer.Interval = TimeSpan.FromMilliseconds(milliseconds);
        timer.IsRepeating = repeat;
        timer.Tick += (_, _) => action();
        return timer;
    }

    private static void Restart(DispatcherQueueTimer timer)
    {
        timer.Stop();
        timer.Start();
    }

    private void OnClosed(object sender, WindowEventArgs args)
    {
        _clock.Stop();
        _seek.Stop();
        _volume.Stop();
        _catalogRefresh.Stop();
        _lifetime.Cancel();
        Daemon.Dispose();
        _lifetime.Dispose();
    }

    private void OnDaemonChanged(object? sender, PropertyChangedEventArgs args)
    {
        switch (args.PropertyName)
        {
            case nameof(Daemon.Status) when !Daemon.Connected:
                PageMessage.Text = Daemon.Status;
                break;
            case nameof(Daemon.Connected):
                ShowConnection();
                UpdatePlayer();
                break;
            case nameof(Daemon.CommandError):
                PlaybackError.Message = Daemon.CommandError;
                PlaybackError.IsOpen = Daemon.CommandError.Length > 0;
                break;
        }
    }

    private void ShowConnection()
    {
        if (Daemon.Connected)
        {
            SourceLabel.Text = "Connected";
            return;
        }

        _pageLoad?.Cancel();
        _queueLoad?.Cancel();
        _seek.Stop();
        _volume.Stop();
        SourceLabel.Text = "Offline";
        PlaylistList.ItemsSource = null;
        PlaylistMessage.Text = "Connect to kopuzd to see your playlists.";
        QueueList.ItemsSource = null;
        QueueMessage.Text = "Connect to kopuzd to see the queue.";
        _rows.Clear();
        PageRows.ItemsSource = null;
        HomeAlbums.ItemsSource = null;
        SectionTitle.Visibility = Visibility.Collapsed;
        LoadMoreButton.Visibility = Visibility.Collapsed;
        ShowPageMessage(Daemon.Status, "Your library will appear when Kopuz connects.");
    }

    private void OnNavigate(object sender, RoutedEventArgs args)
    {
        if (sender is Button { Tag: string page })
        {
            Navigate(new Route(page));
        }
    }

    private void OnNativeNavigate(NavigationView sender, NavigationViewItemInvokedEventArgs args)
    {
        if (args.InvokedItemContainer?.Tag is string page)
        {
            Navigate(new Route(page));
        }
    }

    private void Navigate(Route route)
    {
        if (route != _route)
        {
            _back.Push(_route);
            _forward.Clear();
            _route = route;
        }
        UpdateNavigation();
        _ = LoadPageAsync();
    }

    private void OnBack(object sender, RoutedEventArgs args)
    {
        if (_back.TryPop(out var previous))
        {
            _forward.Push(_route);
            _route = previous;
            UpdateNavigation();
            _ = LoadPageAsync();
        }
    }

    private void OnForward(object sender, RoutedEventArgs args)
    {
        if (_forward.TryPop(out var next))
        {
            _back.Push(_route);
            _route = next;
            UpdateNavigation();
            _ = LoadPageAsync();
        }
    }

    private void UpdateNavigation()
    {
        BackButton.IsEnabled = _back.Count > 0;
        ForwardButton.IsEnabled = _forward.Count > 0;
        PageTitle.Text = _route.Title ?? _route.Name;
        NativeNavigation.SelectedItem = _route.Name switch
        {
            "Home" => NativeHome,
            "Library" => NativeLibrary,
            "Discover" => NativeDiscover,
            "Radio" => NativeRadio,
            "Favorites" => NativeFavorites,
            _ => null,
        };
        foreach (var (page, button) in _navigation)
        {
            var selected = _route.Name == page;
            if (selected)
            {
                button.Background = Brush("Selected");
                button.Foreground = Brush("Accent");
            }
            else
            {
                button.ClearValue(Control.BackgroundProperty);
                button.ClearValue(Control.ForegroundProperty);
            }
            AutomationProperties.SetItemStatus(button, selected ? "Current page" : "");
        }
    }

    private Brush Brush(string key) => (Brush)Shell.Resources[key];

    private void OnSearch(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        var query = args.QueryText.Trim();
        if (query.Length > 0)
        {
            Navigate(new Route("Search", query, $"Search results for “{query}”"));
        }
    }

    private void OnFocusSearch(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        SearchBox.Focus(FocusState.Keyboard);
        args.Handled = true;
    }

    private void OnShellSizeChanged(object sender, SizeChangedEventArgs args)
    {
        if (_ready)
        {
            ApplyWidth(args.NewSize.Width);
        }
    }

    private void ApplyWidth(double width)
    {
        if (_appearance == Appearance.Windows)
        {
            var wide = width >= 850;
            NativeNavigation.PaneDisplayMode = wide ? NavigationViewPaneDisplayMode.Left : NavigationViewPaneDisplayMode.LeftCompact;
            NativeNavigation.IsPaneOpen = wide;
            NativeNavigation.Width = wide ? NativeNavigation.OpenPaneLength : NativeNavigation.CompactPaneLength;
            width = Math.Max(0, width - NativeNavigation.Width);
        }
        var queueOpen = QueueToggle.IsChecked == true;
        var playlistsOpen = PlaylistsToggle.IsChecked == true;
        var compact = width < 1000;
        var compactLabels = compact ? Visibility.Collapsed : Visibility.Visible;
        HomeLabel.Visibility = LibraryLabel.Visibility = DiscoverLabel.Visibility =
            RadioLabel.Visibility = FavoritesLabel.Visibility = compactLabels;
        SourceLabel.Visibility = compact ? Visibility.Collapsed : Visibility.Visible;
        VolumeSlider.Visibility = width < 820 ? Visibility.Collapsed : Visibility.Visible;
        CoverTile.Visibility = width < 640 ? Visibility.Collapsed : Visibility.Visible;
        QueuePane.Visibility = queueOpen ? Visibility.Visible : Visibility.Collapsed;
        QueuePane.Width = width < 760 ? Math.Clamp(width * 0.37, 142, 260) : 304;
        PlaylistsPane.Width = width < 680 ? Math.Clamp(width * 0.35, 140, 220) : 260;
        PlaylistsPane.Visibility = playlistsOpen && (!queueOpen || width >= 985)
            ? Visibility.Visible : Visibility.Collapsed;
    }

    private void OnPlaylistsToggle(object sender, RoutedEventArgs args)
    {
        var bodyWidth = Shell.ActualWidth - (_appearance == Appearance.Windows ? NativeNavigation.Width : 0);
        if (PlaylistsToggle.IsChecked == true && bodyWidth < 985)
        {
            QueueToggle.IsChecked = false;
        }
        ApplyWidth(Shell.ActualWidth);
    }

    private void OnQueueToggle(object sender, RoutedEventArgs args)
    {
        ApplyWidth(Shell.ActualWidth);
        _ = RefreshQueueAsync();
    }

    private async Task RefreshCatalogAsync()
    {
        if (!Daemon.Connected)
        {
            return;
        }

        var token = _lifetime.Token;
        try
        {
            var sources = await Daemon.Api.GetSourcesAsync(new GetSourcesRequest(), cancellationToken: token);
            if (token.IsCancellationRequested || !Daemon.Connected) return;
            _source = sources.Sources.FirstOrDefault(source => source.Active);
            SourceLabel.Text = _source?.Name ?? "Connected";
            var discover = _source?.Capabilities?.Discover == true;
            NativeDiscover.Visibility = DiscoverButton.Visibility = discover ? Visibility.Visible : Visibility.Collapsed;
            if (!discover && _route.Name == "Discover")
            {
                Navigate(new Route("Home"));
            }
        }
        catch (RpcException) when (!token.IsCancellationRequested)
        {
            SourceLabel.Text = "Connected";
        }
        catch (RpcException) when (token.IsCancellationRequested)
        {
            return;
        }

        await Task.WhenAll(LoadPageAsync(), RefreshPlaylistsAsync(token));
    }

    private async Task RefreshPlaylistsAsync(CancellationToken token)
    {
        try
        {
            var catalog = await Daemon.Api.GetPlaylistsAsync(new GetPlaylistsRequest(), cancellationToken: token);
            if (token.IsCancellationRequested || !Daemon.Connected) return;
            PlaylistList.ItemsSource = catalog.Playlists.Select(playlist => new MusicRow(
                playlist.Name, playlist.TrackKeys.Count == 1 ? "1 track" : $"{playlist.TrackKeys.Count} tracks",
                "\uE8FD", Value: playlist)).ToArray();
            PlaylistMessage.Text = catalog.Playlists.Count == 0 ? "No playlists yet." : "";
        }
        catch (RpcException error) when (!token.IsCancellationRequested && Daemon.Connected)
        {
            PlaylistList.ItemsSource = null;
            PlaylistMessage.Text = error.Status.Detail;
        }
        catch (RpcException)
        {
        }
    }

    private async Task RefreshQueueAsync()
    {
        _queueLoad?.Cancel();
        if (!Daemon.Connected || QueueToggle.IsChecked != true) return;

        using var request = CancellationTokenSource.CreateLinkedTokenSource(_lifetime.Token);
        _queueLoad = request;
        try
        {
            var queue = await Daemon.Api.GetQueueSnapshotAsync(new GetQueueSnapshotRequest(), cancellationToken: request.Token);
            if (request.IsCancellationRequested) return;
            var order = queue.Shuffle && queue.ShuffleOrder.Count > 0
                ? queue.ShuffleOrder.AsEnumerable()
                : Enumerable.Range(0, queue.Items.Count).Select(index => (uint)index);
            QueueList.ItemsSource = order.Select((index, position) => (index, position))
                .Where(entry => entry.index < queue.Items.Count).Select(entry =>
            {
                var row = TrackRow(queue.Items[(int)entry.index]);
                return queue.HasPosition && entry.position == queue.Position ? row with { Glyph = "\uE768" } : row;
            }).ToArray();
            QueueMessage.Text = queue.Items.Count == 0 ? "The queue is empty." : "";
        }
        catch (RpcException error) when (!request.IsCancellationRequested)
        {
            QueueList.ItemsSource = null;
            QueueMessage.Text = error.Status.Detail;
        }
        catch (RpcException)
        {
        }
        finally
        {
            if (ReferenceEquals(_queueLoad, request)) _queueLoad = null;
        }
    }

    private async Task LoadPageAsync(bool more = false)
    {
        _pageLoad?.Cancel();
        if (!Daemon.Connected) return;

        using var request = CancellationTokenSource.CreateLinkedTokenSource(_lifetime.Token);
        _pageLoad = request;
        var token = request.Token;
        var route = _route;
        if (!more)
        {
            _offset = 0;
            _rows.Clear();
            PageRows.ItemsSource = null;
            HomeAlbums.ItemsSource = null;
            HomeAlbums.Visibility = route.Name == "Home" ? Visibility.Visible : Visibility.Collapsed;
            PageRows.Visibility = route.Name == "Home" ? Visibility.Collapsed : Visibility.Visible;
            SectionTitle.Visibility = Visibility.Collapsed;
            ShowPageMessage("Loading…");
        }
        LoadMoreButton.Visibility = Visibility.Collapsed;
        try
        {
            var (rows, next, heading) = await ReadPageAsync(route, _offset, token);
            if (token.IsCancellationRequested) return;
            _rows.AddRange(rows);
            _offset = next ?? 0;
            if (route.Name == "Home")
            {
                HomeAlbums.ItemsSource = _rows.ToArray();
            }
            else
            {
                PageRows.ItemsSource = _rows.ToArray();
            }
            SectionTitle.Text = heading;
            SectionTitle.Visibility = _rows.Count > 0 && heading.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
            LoadMoreButton.Visibility = next.HasValue ? Visibility.Visible : Visibility.Collapsed;
            if (_rows.Count > 0)
            {
                PageEmpty.Visibility = Visibility.Collapsed;
            }
            else if (route.Name == "Home")
            {
                ShowPageMessage("No albums found in your library.", "Add music to get started.");
            }
            else
            {
                ShowPageMessage(route.Name == "Search" ? "No results found." : "Nothing to show yet.");
            }
        }
        catch (RpcException error) when (!token.IsCancellationRequested)
        {
            if (more)
            {
                LoadMoreButton.Visibility = Visibility.Visible;
                PlaybackError.Message = error.Status.Detail;
                PlaybackError.IsOpen = true;
            }
            else
            {
                ShowPageMessage("Couldn't load this page.", error.Status.Detail);
            }
        }
        catch (RpcException)
        {
        }
        finally
        {
            if (ReferenceEquals(_pageLoad, request)) _pageLoad = null;
        }
    }

    private async Task<(IEnumerable<MusicRow> Rows, uint? Next, string Heading)> ReadPageAsync(
        Route route, uint offset, CancellationToken token)
    {
        switch (route.Name)
        {
            case "Home":
                var albums = await Daemon.Api.GetRecentlyAddedAlbumsAsync(new Page { Limit = 12 }, cancellationToken: token);
                return (albums.Albums.Select(AlbumRow), null, "Recently added");
            case "Library":
            case "Favorites":
                var tracks = await Daemon.Api.GetTracksAsync(new TracksRequest
                {
                    Filter = route.Name == "Favorites" ? new TrackFilter { Favorite = true } : new TrackFilter(),
                    Page = new Page { Offset = offset, Limit = PageSize },
                }, cancellationToken: token);
                return PagedTracks(tracks, offset);
            case "Album":
                var albumTracks = await Daemon.Api.GetAlbumTracksAsync(new AlbumTracksRequest
                {
                    Id = route.Id!, Page = new Page { Offset = offset, Limit = PageSize },
                }, cancellationToken: token);
                return PagedTracks(albumTracks, offset);
            case "Playlist":
                var keys = route.PlaylistKeys ?? [];
                var request = new TracksByKeysRequest();
                request.Keys.AddRange(keys.Skip((int)offset).Take((int)PageSize));
                var playlist = await Daemon.Api.GetTracksByKeysAsync(request, cancellationToken: token);
                var next = offset + (uint)request.Keys.Count;
                return (playlist.Items.Select(TrackRow), next < keys.Length ? next : null, "");
            case "Search":
                var results = await Daemon.Api.SearchAsync(new SearchRequest { Query = route.Id! }, cancellationToken: token);
                return (results.Tracks.Select(TrackRow).Concat(results.Albums.Select(AlbumRow)), null, "");
            case "Radio":
                var stations = await Daemon.Api.GetRadioStationsAsync(new GetRadioStationsRequest(), cancellationToken: token);
                return (stations.Stations.Where(station => station.Streams.Count > 0).Select(station =>
                    new MusicRow(station.Name, station.Description, "\uE704", Value: station)), null, "");
            case "Discover" when _source?.Capabilities?.Discover == true:
                var discover = await Daemon.Api.GetDiscoverRowsAsync(new GetDiscoverRowsRequest(), cancellationToken: token);
                return (discover.NeverPlayed.Select(AlbumRow).Concat(discover.ForgottenFavorites.Select(TrackRow)), null, "");
            default:
                return ([], null, "");
        }
    }

    private static (IEnumerable<MusicRow>, uint?, string) PagedTracks(TrackPage page, uint offset)
    {
        var next = offset + (uint)page.Items.Count;
        return (page.Items.Select(TrackRow), page.Items.Count > 0 && next < page.Total ? next : null, "");
    }

    private static MusicRow TrackRow(TrackInfo track) => new(track.Title, track.Artist, "\uE8D6",
        track.HasDurationMs ? FormatTime(track.DurationMs) : "", track);

    private static MusicRow AlbumRow(AlbumInfo album) => new(album.Title, album.Artist, "\uE958", Value: album);

    private void ShowPageMessage(string message, string detail = "")
    {
        PageMessage.Text = message;
        PageDetail.Text = detail;
        PageDetail.Visibility = detail.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        PageEmpty.Visibility = Visibility.Visible;
    }

    private void OnLoadMore(object sender, RoutedEventArgs args) => _ = LoadPageAsync(more: true);

    private void OnPlaylistClick(object sender, ItemClickEventArgs args)
    {
        if (args.ClickedItem is MusicRow { Value: PlaylistInfo playlist })
        {
            Navigate(new Route("Playlist", playlist.Id, playlist.Name, playlist.TrackKeys.ToArray()));
        }
    }

    private void OnPageItemClick(object sender, ItemClickEventArgs args)
    {
        if (!Daemon.Connected || args.ClickedItem is not MusicRow row) return;
        switch (row.Value)
        {
            case AlbumInfo album:
                Navigate(new Route("Album", album.Id, album.Title));
                break;
            case TrackInfo track:
                PlayTrack(row, track);
                break;
            case RadioStationInfo station:
                Daemon.Play(new QueueContext { Radio = new QueueContext.Types.Radio
                {
                    StationId = station.Id, StreamId = station.Streams[0].Id,
                }});
                break;
        }
    }

    private void PlayTrack(MusicRow selected, TrackInfo track)
    {
        if (_route.Name == "Search" && _source?.Capabilities?.SearchRadio == true)
        {
            Daemon.Play(new QueueContext { TrackRadio = new QueueContext.Types.Key { Key_ = track.Key } });
            return;
        }

        var tracks = _rows.Where(row => row.Value is TrackInfo).ToArray();
        var index = Array.FindIndex(tracks, row => ReferenceEquals(row, selected));
        if (index < 0) return;
        var keys = new QueueContext.Types.TrackKeys();
        keys.Keys.AddRange(tracks.Select(row => ((TrackInfo)row.Value!).Key));
        Daemon.Play(new QueueContext { Tracks = keys }, (uint)index);
    }

    private void UpdatePlayer()
    {
        var state = Daemon.State;
        var row = Daemon.Connected ? state?.Fading?.Row ?? state?.Row : null;
        if (_trackKey != row?.Key)
        {
            _trackKey = row?.Key;
            _seek.Stop();
            PlayerCover.Source = null;
            _ = LoadCoverAsync(row);
        }

        var connected = Daemon.Connected;
        var repeat = state?.Queue?.Loop ?? LoopMode.None;
        var shuffled = state?.Queue?.Shuffle == true;
        ShuffleButton.IsEnabled = connected;
        RepeatButton.IsEnabled = connected;
        MuteButton.IsEnabled = connected;
        VolumeSlider.IsEnabled = connected;
        ShuffleButton.Foreground = shuffled ? Brush("Accent") : Brush("MutedText");
        RepeatButton.Foreground = repeat is LoopMode.Track or LoopMode.Queue ? Brush("Accent") : Brush("MutedText");
        RepeatIcon.Glyph = repeat == LoopMode.Track ? "\uE8ED" : "\uE8EE";
        AutomationProperties.SetItemStatus(ShuffleButton, shuffled ? "On" : "Off");
        AutomationProperties.SetItemStatus(RepeatButton, repeat switch
        {
            LoopMode.Track => "Repeat track",
            LoopMode.Queue => "Repeat queue",
            _ => "Off",
        });

        VolumeIcon.Glyph = state?.Muted == true ? "\uE74F" : "\uE767";
        var muteLabel = state?.Muted == true ? "Unmute" : "Mute";
        AutomationProperties.SetName(MuteButton, muteLabel);
        ToolTipService.SetToolTip(MuteButton, muteLabel);
        _changingSliders = true;
        if (!_volume.IsRunning && state is not null)
        {
            VolumeSlider.Value = state.Volume * 100;
        }
        var duration = row?.DurationMs ?? 0;
        SeekBar.Maximum = Math.Max(1, duration);
        SeekBar.IsEnabled = connected && row?.Seekable == true && duration > 0 && state?.Fading is null;
        Duration.Text = FormatTime(duration);
        _changingSliders = false;
        UpdatePosition();
    }

    private async Task LoadCoverAsync(TrackInfo? row)
    {
        _coverLoad?.Cancel();
        if (row?.Artwork is null || !Daemon.Connected) return;

        using var request = CancellationTokenSource.CreateLinkedTokenSource(_lifetime.Token);
        _coverLoad = request;
        try
        {
            var image = await ReadArtworkAsync(new ArtworkRequest { Track = row.Key }, 96, request.Token);
            if (!request.IsCancellationRequested) PlayerCover.Source = image;
        }
        finally
        {
            if (ReferenceEquals(_coverLoad, request)) _coverLoad = null;
        }
    }

    private void OnAlbumCoverLoaded(object sender, RoutedEventArgs args) => _ = LoadAlbumCoverAsync((Image)sender);

    private void OnAlbumCoverContextChanged(FrameworkElement sender, DataContextChangedEventArgs args)
    {
        if (sender.IsLoaded) _ = LoadAlbumCoverAsync((Image)sender);
    }

    private void OnAlbumCoverUnloaded(object sender, RoutedEventArgs args) => CancelAlbumCover((Image)sender);

    private void CancelAlbumCover(Image image)
    {
        if (_albumCovers.Remove(image, out var previous)) previous.Cancel();
    }

    private async Task LoadAlbumCoverAsync(Image image)
    {
        CancelAlbumCover(image);
        image.Source = null;
        if (!Daemon.Connected || image.DataContext is not MusicRow { Value: AlbumInfo { Artwork: not null } album })
        {
            return;
        }

        using var request = CancellationTokenSource.CreateLinkedTokenSource(_lifetime.Token);
        _albumCovers[image] = request;
        try
        {
            var cover = await ReadArtworkAsync(new ArtworkRequest { Album = album.Id }, 288, request.Token);
            if (!request.IsCancellationRequested) image.Source = cover;
        }
        finally
        {
            if (_albumCovers.TryGetValue(image, out var active) && ReferenceEquals(active, request))
            {
                _albumCovers.Remove(image);
            }
        }
    }

    private async Task<BitmapImage?> ReadArtworkAsync(ArtworkRequest artwork, int width, CancellationToken token)
    {
        try
        {
            using var response = Daemon.Api.GetArtwork(artwork, cancellationToken: token);
            using var stream = new InMemoryRandomAccessStream();
            await foreach (var chunk in response.ResponseStream.ReadAllAsync(token))
            {
                if (stream.Size + (ulong)chunk.Data.Length > 8 * 1024 * 1024) return null;
                await stream.WriteAsync(chunk.Data.ToByteArray().AsBuffer());
            }
            stream.Seek(0);
            var image = new BitmapImage { DecodePixelWidth = width };
            await image.SetSourceAsync(stream);
            return image;
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or System.Runtime.InteropServices.COMException)
        {
            System.Diagnostics.Debug.WriteLine(error.Message);
            return null;
        }
    }

    private void UpdatePosition()
    {
        if (_seek.IsRunning) return;
        var position = Math.Min(SeekBar.Maximum, Daemon.PositionMs);
        _changingSliders = true;
        SeekBar.Value = position;
        _changingSliders = false;
        Elapsed.Text = FormatTime((ulong)position);
    }

    private static string FormatTime(ulong milliseconds)
    {
        var seconds = milliseconds / 1000;
        return seconds >= 3600
            ? $"{seconds / 3600}:{seconds / 60 % 60:00}:{seconds % 60:00}"
            : $"{seconds / 60}:{seconds % 60:00}";
    }

    private void OnSeekChanged(object sender, RangeBaseValueChangedEventArgs args)
    {
        if (!_ready || _changingSliders || !SeekBar.IsEnabled) return;
        Elapsed.Text = FormatTime((ulong)args.NewValue);
        Restart(_seek);
    }

    private void OnVolumeChanged(object sender, RangeBaseValueChangedEventArgs args)
    {
        if (_ready && !_changingSliders && VolumeSlider.IsEnabled)
        {
            Restart(_volume);
        }
    }

    private void OnToggle(object sender, RoutedEventArgs args) => Daemon.Toggle();
    private void OnNext(object sender, RoutedEventArgs args) => Daemon.Next();
    private void OnPrevious(object sender, RoutedEventArgs args) => Daemon.Previous();
    private void OnMute(object sender, RoutedEventArgs args) => Daemon.SetMuted(Daemon.State?.Muted != true);
    private void OnShuffle(object sender, RoutedEventArgs args) =>
        Daemon.SetMode(new SetMode { Shuffle = Daemon.State?.Queue?.Shuffle != true });

    private void OnRepeat(object sender, RoutedEventArgs args) => Daemon.SetMode(new SetMode
    {
        Loop = Daemon.State?.Queue?.Loop switch
        {
            LoopMode.Queue => LoopMode.Track,
            LoopMode.Track => LoopMode.None,
            _ => LoopMode.Queue,
        },
    });

    private sealed record Route(string Name, string? Id = null, string? Title = null, string[]? PlaylistKeys = null);
}

public sealed record MusicRow(string Title, string Detail, string Glyph, string Time = "", object? Value = null)
{
    public override string ToString() => Title;
}
