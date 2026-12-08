using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

public sealed partial class MainWindow
{
    private uint _networkRevision;
    private OfflineMode _offlineMode;

    private void OnOpenJobs(object sender, RoutedEventArgs args) => Navigate(NavigationRoute("Jobs"));

    private void OnOpenDownloads(object sender, RoutedEventArgs args) => Navigate(new Route("Downloads"));

    private void OnOpenListeningHistory(object sender, RoutedEventArgs args) =>
        Navigate(new Route("Listening", Title: "Listening history"));

    private async Task<(IEnumerable<MusicRow>, uint?, string)> ReadListeningHistoryAsync(CancellationToken token)
    {
        var stats = await Daemon.Api.GetListeningStatsAsync(new ListeningStatsRequest { Days = 30 }, cancellationToken: token);
        var tracks = stats.Tracks.Select(track =>
            new MusicRow(track.Title, track.Artist, "\uE8D6", track.Plays == 1 ? "1 play" : $"{track.Plays} plays", track));
        var heading = $"Last 30 days · {stats.Plays} plays · {FormatTime(stats.Seconds * 1000)} listened";
        return (tracks, null, heading);
    }

    private async Task RefreshNetworkStatusAsync()
    {
        var revision = _networkRevision;
        try
        {
            var network = await Daemon.Api.GetNetworkStatusAsync(new GetNetworkStatusRequest(), cancellationToken: _lifetime.Token);
            if (Daemon.Connected && revision == _networkRevision) ReceiveNetworkStatus(network);
        }
        catch (RpcException)
        {
        }
    }

    private void ReceiveNetworkStatus(NetworkStatus network)
    {
        _networkRevision++;
        _offlineMode = network.OfflineMode;
        OfflineCommand.IsChecked = _offlineMode != OfflineMode.Off;
    }

    private async void OnToggleOffline(object sender, RoutedEventArgs args)
    {
        if (!Daemon.Connected) return;
        OfflineCommand.IsEnabled = false;
        try
        {
            var network = await Daemon.Api.SetOfflineAsync(new SetOfflineRequest { Offline = OfflineCommand.IsChecked == true },
                cancellationToken: _lifetime.Token);
            ReceiveNetworkStatus(network);
            await RefreshCatalogAsync();
        }
        catch (RpcException error)
        {
            OfflineCommand.IsChecked = _offlineMode != OfflineMode.Off;
            ShowError(error);
        }
        finally
        {
            OfflineCommand.IsEnabled = Daemon.Connected;
        }
    }

    private async Task<(IEnumerable<MusicRow>, uint?, string)> ReadDownloadsAsync(uint offset, CancellationToken token)
    {
        var downloads = await Daemon.Api.GetDownloadsAsync(new GetDownloadsRequest(), cancellationToken: token);
        var request = new TracksByKeysRequest();
        request.Keys.AddRange(downloads.Keys.Skip((int)offset).Take((int)PageSize));
        if (request.Keys.Count == 0) return ([], null, "");
        var tracks = await Daemon.Api.GetTracksByKeysAsync(request, cancellationToken: token);
        return (tracks.Items.Select(TrackRow), NextPage(offset, request.Keys.Count, (uint)downloads.Keys.Count), "");
    }

    private static MusicRow JobRow(JobStatus job)
    {
        var name = job.Kind switch
        {
            JobKind.Scan => "Music folder scan",
            JobKind.LibrarySync => "Library sync",
            JobKind.FavoritesSync => "Favorites sync",
            JobKind.PlaylistSync => "Playlist sync",
            JobKind.Download or JobKind.UrlDownload => "Download",
            JobKind.AudioRip => "Audio CD rip",
            _ => "Background job",
        };
        var progress = job.State == JobState.Running && job.HasCurrent
            ? job.HasTotal ? $"{job.Current} / {job.Total}" : job.Current.ToString()
            : "";
        var detail = job.HasMessage ? job.Message : job.State == JobState.Running && job.Phase.Length > 0
            ? job.Phase : job.State.ToString();
        return new MusicRow(name, detail, "\uE823", progress, job);
    }

    private async Task ShowRunningJobAsync(JobStatus job)
    {
        var row = JobRow(job);
        try
        {
            var dialog = SourceDialog(row.Title, new TextBlock { Text = row.Detail, TextWrapping = TextWrapping.Wrap }, "Stop task");
            if (await dialog.ShowAsync() == ContentDialogResult.Primary)
            {
                await Daemon.Api.CancelJobAsync(new JobId { Id = job.Id }, cancellationToken: _lifetime.Token);
                if (_route.Name == "Jobs") await LoadPageAsync();
            }
        }
        catch (RpcException error)
        {
            ShowError(error);
        }
    }

    private async Task ChangeDownloadAsync(TrackInfo track)
    {
        try
        {
            if (track.Offline)
                await Daemon.Api.RemoveDownloadAsync(new TrackRef { Key = track.Key }, cancellationToken: _lifetime.Token);
            else
                await Daemon.Api.StartDownloadsAsync(new DownloadRequest { Keys = { track.Key } }, cancellationToken: _lifetime.Token);
            if (_route.Name == "Downloads") await LoadPageAsync();
        }
        catch (RpcException error)
        {
            ShowError(error);
        }
    }
}
