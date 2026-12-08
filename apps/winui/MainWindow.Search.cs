using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

public sealed partial class MainWindow
{
    private CancellationTokenSource? _suggestionLoad;
    private bool _settingSearchFilter;
    private string _continuation = "";

    private async void OnSearchTextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (!_ready || args.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
        _suggestionLoad?.Cancel();
        var query = sender.Text.Trim();
        if (!Daemon.Connected || query.Length == 0)
        {
            sender.ItemsSource = null;
            return;
        }
        using var request = CancellationTokenSource.CreateLinkedTokenSource(_lifetime.Token);
        _suggestionLoad = request;
        try
        {
            await Task.Delay(180, request.Token);
            var results = await Daemon.Api.GetSearchSuggestionsAsync(new SearchSuggestionsRequest { Query = query },
                cancellationToken: request.Token);
            if (!request.IsCancellationRequested)
            {
                sender.ItemsSource = results.Suggestions.Select(item => item.Text).Distinct().Take(10).ToArray();
            }
        }
        catch (OperationCanceledException) when (request.IsCancellationRequested)
        {
        }
        catch (RpcException)
        {
            if (!request.IsCancellationRequested) sender.ItemsSource = null;
        }
        finally
        {
            if (ReferenceEquals(_suggestionLoad, request)) _suggestionLoad = null;
        }
    }

    private void UpdateSearchFilters()
    {
        if (_route.Name != "Search" || _source?.Capabilities?.SearchFilters is not { Count: > 0 } filters)
        {
            SearchFilters.Visibility = Visibility.Collapsed;
            return;
        }
        var options = filters.Select(filter => new SearchChoice(filter.Id, WireText.Render(filter.Label, filter.Id)))
            .Prepend(new SearchChoice("", "All results")).ToArray();
        _settingSearchFilter = true;
        SearchFilters.ItemsSource = options;
        SearchFilters.SelectedItem = options.FirstOrDefault(option => option.Id == (_route.Filter ?? "")) ?? options[0];
        SearchFilters.Visibility = Visibility.Visible;
        _settingSearchFilter = false;
    }

    private void OnSearchFilterChanged(object sender, SelectionChangedEventArgs args)
    {
        if (_ready && !_settingSearchFilter && _route.Name == "Search" &&
            SearchFilters.SelectedItem is SearchChoice choice)
        {
            Navigate(_route with { Filter = choice.Id.Length == 0 ? null : choice.Id });
        }
    }

    private (IEnumerable<MusicRow>, uint?, string) CursorPage(MusicRow[] rows, string continuation,
        string heading, uint offset, CancellationToken token)
    {
        if (token.IsCancellationRequested) return ([], null, "");
        var next = continuation.Length > 0 && continuation != _continuation
            ? offset + (uint)Math.Max(1, rows.Length) : (uint?)null;
        _continuation = continuation;
        return (rows, next, heading);
    }

    private async Task<(IEnumerable<MusicRow>, uint?, string)> ReadDiscoverAsync(uint offset, CancellationToken token)
    {
        var request = new CatalogRequest();
        if (_continuation.Length > 0) request.Continuation = _continuation;
        try
        {
            var feed = await Daemon.Api.GetCatalogAsync(request, cancellationToken: token);
            var rows = CatalogRows(feed.Shelves);
            if (rows.Length > 0 || offset > 0 || feed.Continuation.Length > 0)
                return CursorPage(rows, feed.Continuation, "", offset, token);
        }
        catch (RpcException error) when (offset == 0 && error.StatusCode == StatusCode.Unimplemented)
        {
        }
        var discover = await Daemon.Api.GetDiscoverRowsAsync(new GetDiscoverRowsRequest(), cancellationToken: token);
        return (CatalogRows([new CatalogShelf { Items = { discover.Mixes } }])
            .Concat(discover.NeverPlayed.Select(AlbumRow)).Concat(discover.ForgottenFavorites.Select(TrackRow)), null, "");
    }

    private async Task<(IEnumerable<MusicRow>, uint?, string)> ReadCatalogDetailAsync(Route route, uint offset, CancellationToken token)
    {
        var request = new CatalogDetailRequest { Kind = route.CatalogKind, Id = route.Id! };
        if (_continuation.Length > 0) request.Continuation = _continuation;
        var detail = await Daemon.Api.GetCatalogDetailAsync(request, cancellationToken: token);
        var rows = detail.Tracks.Select(TrackRow).Concat(CatalogRows(detail.Shelves)).ToArray();
        return CursorPage(rows, detail.Continuation, detail.Subtitle, offset, token);
    }

    private static MusicRow[] CatalogRows(IEnumerable<CatalogShelf> shelves) => shelves.SelectMany(shelf => shelf.Items)
        .Where(item => item.Track is not null || item.Kind is CatalogItemKind.CatalogItemAlbum or CatalogItemKind.CatalogItemPlaylist or
            CatalogItemKind.CatalogItemArtist or CatalogItemKind.CatalogItemPage or CatalogItemKind.CatalogItemPodcast)
        .Select(item => item.Track is { } track ? TrackRow(track) :
            new MusicRow(item.Title, item.Subtitle, "\uE9A9", Value: item)).ToArray();

    private sealed record SearchChoice(string Id, string Label)
    {
        public override string ToString() => Label;
    }
}
