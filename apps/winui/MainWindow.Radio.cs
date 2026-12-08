using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

public sealed partial class MainWindow
{
    private async Task<(IEnumerable<MusicRow>, uint?, string)> ReadRadioAsync(string query, CancellationToken token)
    {
        var stations = query.Length == 0
            ? await Daemon.Api.GetRadioStationsAsync(new GetRadioStationsRequest(), cancellationToken: token)
            : await Daemon.Api.SearchRadioAsync(new SearchRadioRequest { Query = query, Limit = PageSize }, cancellationToken: token);
        var rows = stations.Stations.Where(station => station.Streams.Count > 0);
        if (_appearance == Appearance.Windows && query.Length == 0) rows = rows.OrderByDescending(station => station.Pinned);
        return (rows.Select(station => new MusicRow(station.Name, station.Description, station.Pinned ? "\uE718" : "\uE704",
            Value: station)), null, "");
    }

    private void PlayStation(RadioStationInfo station, RadioStreamInfo stream) =>
        Daemon.Play(new QueueContext { Radio = new QueueContext.Types.Radio { StationId = station.Id, StreamId = stream.Id } });

    private void AddStationActions(MenuFlyout menu, RadioStationInfo station)
    {
        AddMenuAction(menu, station.Pinned ? "Unpin station" : "Pin station", () => _ = PinStationAsync(station));
        if (station.Streams.Count < 2) return;
        foreach (var stream in station.Streams)
        {
            var label = WireText.Render(new Text { Kind = TextKind.Key, Value = stream.Name }, stream.Name);
            AddMenuAction(menu, $"Play {label}", () => PlayStation(station, stream));
        }
    }

    private async Task PinStationAsync(RadioStationInfo station)
    {
        try
        {
            await Daemon.Api.PinRadioStationAsync(new PinRadioStationRequest { Id = station.Id, Pinned = !station.Pinned },
                cancellationToken: _lifetime.Token);
            if (_route.Name == "Radio") await LoadPageAsync();
        }
        catch (RpcException error)
        {
            ShowError(error);
        }
    }
}
