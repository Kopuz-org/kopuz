using Grpc.Core;
using Kopuz.Controls;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Pages;

/// <summary>Search results: the source's filters, albums and its own shelves, then the songs.</summary>
public sealed partial class SearchPage : KopuzPage
{
    private string? _filter;
    private string _continuation = "";
    private string? _correction;
    private TrackSet? _set;
    private bool _choosing;

    public SearchPage()
    {
        InitializeComponent();
        TrackDrag.Enable(List);
    }

    private string Query => Parameter as string ?? "";

    protected override void ShowDisconnected()
    {
        List.ItemsSource = null;
        State.Content = Disconnected();
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        TitleText.Text = $"Results for “{Query}”";
        BuildFilters();
        Shelves.Children.Clear();
        SongsTitle.Visibility = MoreButton.Visibility = CorrectionLink.Visibility = Visibility.Collapsed;
        MoreButton.IsEnabled = true;
        List.ItemsSource = null;
        _continuation = "";
        State.Content = new ProgressRing { IsActive = true, Margin = new Thickness(0, 32, 0, 0) };
        _loadToken = token;

        var radio = Session.Capabilities.SearchRadio;
        var set = new TrackSet(TrackColumns.Library)
        {
            OnPlay = radio ? item => Session.Daemon.Play(new QueueContext { TrackRadio = new QueueContext.Types.Key { Key_ = item.Key } }) : null,
        };
        _set = Track(set);
        List.ItemsSource = set.Items;
        await LoadPageAsync(token);
    }

    /// <summary>The current search's token: Show more for an older search is cancelled with it and cannot touch the new results.</summary>
    private CancellationToken _loadToken = new(canceled: true);

    /// <summary>A failed search replaces the spinner with a way to try again; navigating to the same query would not.</summary>
    protected override void ShowError(RpcException error)
    {
        State.Content = Message("\uE783", "Search didn't work", error.Status.Detail, ("Try again", Reload, false));
    }

    private async Task LoadPageAsync(CancellationToken token)
    {
        var request = new SearchRequest { Query = Query };
        if (_filter is { Length: > 0 } filter) request.Filter = filter;
        if (_continuation.Length > 0) request.Continuation = _continuation;
        var results = await Session.Daemon.Api.SearchAsync(request, cancellationToken: token);
        token.ThrowIfCancellationRequested();
        var first = _continuation.Length == 0;
        if (first && results.Albums.Count > 0)
            Shelves.Children.Add(new Shelf("Albums", results.Albums.Select(Tiles.Album).ToList()));
        foreach (var shelf in results.Shelves)
        {
            var tracks = shelf.Items.Where(item => item.Track is not null).Select(item => item.Track).ToList();
            var others = shelf.Items.Where(item => item.Track is null).ToList();
            foreach (var track in tracks)
                if (_set!.Items.All(existing => existing.Key != track.Key)) _set.Add(track);
            if (others.Count > 0)
                Shelves.Children.Add(new Shelf(shelf.Title, others.Select(Tiles.Catalog).ToList(), strapline: shelf.HasStrapline ? shelf.Strapline : null));
        }
        foreach (var track in results.Tracks)
            if (_set!.Items.All(existing => existing.Key != track.Key)) _set.Add(track);
        if (first && results.HasCorrection && results.Correction.Length > 0 && results.Correction != Query)
        {
            _correction = results.Correction;
            CorrectionLink.Content = $"Did you mean “{results.Correction}”?";
            CorrectionLink.Visibility = Visibility.Visible;
        }
        var next = results.HasContinuation ? results.Continuation : "";
        _continuation = next.Length > 0 && next != _continuation ? next : "";
        MoreButton.Visibility = _continuation.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        SongsTitle.Visibility = _set!.Items.Count > 0 && Shelves.Children.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        State.Content = _set.Items.Count == 0 && Shelves.Children.Count == 0
            ? Message("", "No results", $"Nothing matched “{Query}”. Check the spelling or try fewer words.")
            : null;
    }

    private void BuildFilters()
    {
        var filters = Session.Capabilities.SearchFilters;
        _choosing = true;
        Filters.Items.Clear();
        // A filter the new source does not offer would send a search this source cannot run.
        if (_filter is not null && filters.All(filter => filter.Id != _filter)) _filter = null;
        if (filters.Count == 0)
        {
            Filters.Visibility = Visibility.Collapsed;
            _choosing = false;
            return;
        }
        var all = new SelectorBarItem { Text = "All", Tag = "" };
        Filters.Items.Add(all);
        foreach (var filter in filters)
            Filters.Items.Add(new SelectorBarItem { Text = WireText.Render(filter.Label, filter.Id), Tag = filter.Id });
        Filters.SelectedItem = Filters.Items.FirstOrDefault(item => (item.Tag as string) == (_filter ?? "")) ?? all;
        Filters.Visibility = Visibility.Visible;
        _choosing = false;
    }

    private void OnFilterChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        if (_choosing || sender.SelectedItem?.Tag is not string tag) return;
        _filter = tag.Length == 0 ? null : tag;
        Reload();
    }

    private void OnCorrection(object sender, RoutedEventArgs args)
    {
        if (_correction is { } correction) Session.Navigate(typeof(SearchPage), correction);
    }

    private async void OnMore(object sender, RoutedEventArgs args)
    {
        var token = _loadToken;
        MoreButton.IsEnabled = false;
        try { await LoadPageAsync(token); }
        catch (RpcException error) when (!token.IsCancellationRequested) { Session.Error(error); }
        catch (Exception error) when (error is RpcException or OperationCanceledException) { }
        finally { if (token == _loadToken) MoreButton.IsEnabled = true; }
    }
}
