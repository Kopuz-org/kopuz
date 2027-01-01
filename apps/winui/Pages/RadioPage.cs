using Grpc.Core;
using Kopuz.Controls;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Pages;

/// <summary>Internet radio: pinned stations first; the filter box searches the station directory.</summary>
public sealed partial class RadioPage : GridPage
{
    public RadioPage()
    {
        Title = "Radio";
        FilterPlaceholder = "Search stations";
    }

    public override string? Section => "Radio";

    protected override IReadOnlyList<Table> WatchedTables => [Table.Stations];

    protected override async Task LoadAsync(CancellationToken token)
    {
        SetOrders();
        var stations = Query.Length == 0
            ? await Session.Daemon.Api.GetRadioStationsAsync(new GetRadioStationsRequest(), cancellationToken: token)
            : await Session.Daemon.Api.SearchRadioAsync(new SearchRadioRequest { Query = Query, Limit = 120 }, cancellationToken: token);
        token.ThrowIfCancellationRequested();
        if (Query.Length == 0 && stations.Stations.Count == 0)
        {
            try
            {
                stations = await Session.Daemon.Api.SearchRadioAsync(new SearchRadioRequest { Query = "", Limit = 60 }, cancellationToken: token);
            }
            catch (RpcException)
            {
            }
        }
        token.ThrowIfCancellationRequested();
        var tiles = stations.Stations.Where(station => station.Streams.Count > 0)
            .OrderByDescending(station => Query.Length == 0 && station.Pinned)
            .Select(station => Tiles.Station(station, Play, menu => StationMenu(menu, station))).ToList();
        ShowTiles(tiles, "station", () => Query.Length > 0 ? NoMatches() :
            Message("\uEC05", "No stations yet", "Search the station directory above to find something to listen to."));
    }

    private static void Play(RadioStationInfo station, RadioStreamInfo stream) =>
        Session.Daemon.Play(new QueueContext { Radio = new QueueContext.Types.Radio { StationId = station.Id, StreamId = stream.Id } });

    private void StationMenu(MenuFlyout menu, RadioStationInfo station)
    {
        Actions.Add(menu, "Play", "\uE768", () => Play(station, station.Streams[0]));
        if (station.Streams.Count > 1)
        {
            var streams = new MenuFlyoutSubItem { Text = WireText.T("Play stream"), Icon = new FontIcon { Glyph = "\uE93E" } };
            foreach (var stream in station.Streams)
            {
                var item = new MenuFlyoutItem { Text = WireText.Render(new Text { Kind = TextKind.Key, Value = stream.Name }, stream.Name) };
                item.Click += (_, _) => Play(station, stream);
                streams.Items.Add(item);
            }
            menu.Items.Add(streams);
        }
        Actions.Separate(menu);
        Actions.Add(menu, station.Pinned ? "Unpin" : "Pin to Radio", station.Pinned ? "\uE77A" : "\uE718", async () =>
        {
            if (await Session.Try(token => Session.Daemon.Api.PinRadioStationAsync(
                    new PinRadioStationRequest { Id = station.Id, Pinned = !station.Pinned }, cancellationToken: token).ResponseAsync))
                Reload();
        });
    }
}

/// <summary>The source's own feed: its shelves of mixes, albums and playlists.</summary>
public sealed partial class DiscoverPage : KopuzPage
{
    private readonly StackPanel _shelves = new() { Spacing = 28 };
    private readonly ContentPresenter _state = new();
    private readonly Button _more = new() { Content = WireText.T("Show more"), HorizontalAlignment = HorizontalAlignment.Center, Visibility = Visibility.Collapsed };
    private string _continuation = "";
    /// <summary>The current load's token: a reload or leaving cancels it, so an older Show more cannot touch the new shelves.</summary>
    private CancellationToken _loadToken = new(canceled: true);

    public DiscoverPage()
    {
        NavigationCacheMode = Microsoft.UI.Xaml.Navigation.NavigationCacheMode.Enabled;
        var heading = new TextBlock { Text = WireText.T("Discover"), Style = (Style)Application.Current.Resources["PageTitle"] };
        var refresh = new Button { Content = new FontIcon { Glyph = "\uE72C", FontSize = 14 }, VerticalAlignment = VerticalAlignment.Center };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(refresh, WireText.T("Refresh Discover"));
        ToolTipService.SetToolTip(refresh, WireText.T("Refresh"));
        refresh.Click += async (_, _) => { refresh.IsEnabled = false; await Extras.RefreshDiscoverAsync(); refresh.IsEnabled = true; Reload(); };
        var title = new Grid { Margin = new Thickness(36, 0, 36, 0) };
        title.ColumnDefinitions.Add(new ColumnDefinition());
        title.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        title.Children.Add(heading);
        Grid.SetColumn(refresh, 1);
        title.Children.Add(refresh);
        _more.Click += async (_, _) =>
        {
            _more.IsEnabled = false;
            var token = _loadToken;
            try { await LoadPageAsync(token); }
            catch (RpcException error) when (!token.IsCancellationRequested) { Session.Error(error); }
            catch (Exception error) when (error is RpcException or OperationCanceledException) { }
            finally { _more.IsEnabled = true; }
        };
        Content = new ScrollViewer
        {
            HorizontalScrollMode = ScrollMode.Disabled,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Content = new StackPanel { Spacing = 28, Padding = new Thickness(0, 28, 0, 40), Children = { title, _shelves, _state, _more } },
        };
    }

    public override string? Section => "Discover";

    protected override void OnResumed(CancellationToken token) => _loadToken = token;

    protected override void ShowError(RpcException error)
    {
        _shelves.Children.Clear();
        _more.Visibility = Visibility.Collapsed;
        _state.Content = Message("\uE783", "Couldn't load Discover", Session.DescribeError(error), ("Try again", Reload, false));
    }

    protected override void ShowDisconnected()
    {
        _shelves.Children.Clear();
        _state.Content = Disconnected();
        // An old cursor must not be sent once the daemon is gone.
        _continuation = "";
        _more.Visibility = Visibility.Collapsed;
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        _loadToken = token;
        _shelves.Children.Clear();
        _continuation = "";
        _more.Visibility = Visibility.Collapsed;
        _state.Content = LoadingView("Loading Discover…");

        var catalogLoaded = false;
        if (Session.Capabilities.Pages.Count > 1)
        {
            var explore = Session.Capabilities.Pages[1];
            try
            {
                var detail = await Session.Daemon.Api.GetCatalogDetailAsync(
                    new CatalogDetailRequest { Kind = CatalogItemKind.CatalogItemPage, Id = explore.Id }, cancellationToken: token);
                token.ThrowIfCancellationRequested();
                foreach (var shelf in detail.Shelves.Where(shelf => shelf.Items.Count > 0))
                    _shelves.Children.Add(HomePage.CatalogShelfView(shelf));
                catalogLoaded = _shelves.Children.Count > 0;
            }
            catch (RpcException error) when (error.StatusCode != StatusCode.Cancelled)
            {
            }
        }
        if (!catalogLoaded)
        {
            try
            {
                await LoadPageAsync(token);
                catalogLoaded = _shelves.Children.Count > 0;
            }
            catch (RpcException error) when (error.StatusCode == StatusCode.Unimplemented)
            {
            }
        }

        try
        {
            var rows = await Session.Daemon.Api.GetDiscoverRowsAsync(new GetDiscoverRowsRequest(), cancellationToken: token);
            token.ThrowIfCancellationRequested();
            if (rows.Mixes.Count > 0) _shelves.Children.Add(new Shelf("Mixes for you", rows.Mixes.Select(Tiles.Catalog).ToList()));
            if (rows.NeverPlayed.Count > 0) _shelves.Children.Add(new Shelf("Never played", rows.NeverPlayed.Select(Tiles.Album).ToList()));
            if (rows.ForgottenFavorites.Count > 0)
                _shelves.Children.Add(new Shelf("Forgotten favorites",
                    rows.ForgottenFavorites.Select(track => Tiles.Catalog(new CatalogItem { Track = track, Title = track.Title })).ToList()));
        }
        catch (RpcException error) when (error.StatusCode != StatusCode.Cancelled && catalogLoaded)
        {
        }

        _state.Content = _shelves.Children.Count > 0 ? null :
            Message("\uE734", "Nothing to discover yet", "Listen for a while and Kopuz will have suggestions for you.");
    }

    private async Task LoadPageAsync(CancellationToken token)
    {
        var request = new CatalogRequest();
        if (_continuation.Length > 0) request.Continuation = _continuation;
        var feed = await Session.Daemon.Api.GetCatalogAsync(request, cancellationToken: token);
        token.ThrowIfCancellationRequested();
        foreach (var shelf in feed.Shelves.Where(shelf => shelf.Items.Count > 0))
            _shelves.Children.Add(HomePage.CatalogShelfView(shelf));
        var next = feed.HasContinuation ? feed.Continuation : "";
        _continuation = next.Length > 0 && next != _continuation ? next : "";
        _more.Visibility = _continuation.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        _state.Content = null;
    }
}
