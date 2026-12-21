using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Controls;

/// <summary>
/// The strip above every page: a running scan, sync or download with its progress and a Stop button, a playback
/// error, offline mode with the way back, and an available update.
/// </summary>
public sealed class Banners : StackPanel
{
    private readonly Dictionary<string, JobProgress> _jobs = new(StringComparer.Ordinal);
    private readonly InfoBar _job = new() { IsClosable = false, Severity = InfoBarSeverity.Informational };
    private readonly ProgressBar _jobProgress = new() { Margin = new Thickness(0, 0, 0, 10) };
    private readonly Button _jobStop = new() { Content = "Stop" };
    private readonly InfoBar _error = new() { Severity = InfoBarSeverity.Error, Title = "Playback stopped" };
    private readonly InfoBar _offline = new() { Severity = InfoBarSeverity.Warning, IsClosable = false, Title = "You're offline",
        Message = "Kopuz plays only what's downloaded or cached until you go back online." };
    private readonly InfoBar _update = new() { Severity = InfoBarSeverity.Success };
    private string? _dismissedError;
    /// <summary>Jobs that ended, and whether an update event came, while a seed was in flight; a seed is older than both.</summary>
    private readonly HashSet<string> _endedDuringSeed = new(StringComparer.Ordinal);
    private int _seedGeneration;
    private int _updateEvents;
    private UpdateStatus? _updateStatus;

    public Banners()
    {
        Spacing = 8;
        Margin = new Thickness(24, 0, 24, 0);
        _job.Content = _jobProgress;
        _job.ActionButton = _jobStop;
        _jobStop.Click += async (_, _) =>
        {
            _jobStop.IsEnabled = false;
            foreach (var id in _jobs.Keys.ToList())
                await Session.Try(token => Session.Daemon.Api.CancelJobAsync(new JobId { Id = id }, cancellationToken: token).ResponseAsync);
            _jobStop.IsEnabled = true;
        };
        _error.Closed += (_, _) => _dismissedError = ErrorKey();
        var online = new Button { Content = "Go online" };
        online.Click += async (_, _) =>
        {
            online.IsEnabled = false;
            await Session.Try(token => Session.Daemon.Api.SetOfflineAsync(new SetOfflineRequest { Offline = false }, cancellationToken: token).ResponseAsync);
            await Session.RefreshAsync();
            online.IsEnabled = true;
        };
        _offline.ActionButton = online;
        foreach (var bar in new[] { _job, _error, _offline, _update })
        {
            bar.IsOpen = false;
            CollapseWhenClosed(bar);
            Children.Add(bar);
        }

        Session.Daemon.JobProgressed += OnProgress;
        Session.Daemon.JobEnded += OnEnded;
        Session.Daemon.StateChanged += UpdateError;
        Session.Daemon.UpdateChanged += status =>
        {
            _updateEvents++;
            ShowUpdate(status);
        };
        Session.NetworkChanged += UpdateOffline;
        Session.SourceChanged += UpdateOffline;
        Session.Daemon.PropertyChanged += (_, args) =>
        {
            if (args.PropertyName != nameof(Daemon.Connected)) return;
            if (Session.Daemon.Connected) _ = SeedAsync();
            else
            {
                _seedGeneration++;
                _endedDuringSeed.Clear();
                _jobs.Clear();
                foreach (Microsoft.UI.Xaml.Controls.InfoBar bar in Children) bar.IsOpen = false;
            }
        };
    }

    /// <summary>A closed InfoBar still takes its margin and the stack's spacing, so a closed one leaves the layout entirely.</summary>
    public static void CollapseWhenClosed(InfoBar bar)
    {
        bar.Visibility = bar.IsOpen ? Visibility.Visible : Visibility.Collapsed;
        bar.RegisterPropertyChangedCallback(InfoBar.IsOpenProperty, (sender, _) =>
            ((InfoBar)sender).Visibility = ((InfoBar)sender).IsOpen ? Visibility.Visible : Visibility.Collapsed);
    }

    private async Task SeedAsync()
    {
        var generation = ++_seedGeneration;
        _endedDuringSeed.Clear();
        try
        {
            var jobs = await Session.Daemon.Api.GetJobsAsync(new GetJobsRequest(), cancellationToken: Session.Lifetime);
            if (generation != _seedGeneration || !Session.Daemon.Connected) return;
            var live = new Dictionary<string, JobProgress>(_jobs, StringComparer.Ordinal);
            _jobs.Clear();
            foreach (var job in jobs.Jobs.Where(job => job.State == JobState.Running && !_endedDuringSeed.Contains(job.Id)))
            {
                var progress = new JobProgress { Id = job.Id, Kind = job.Kind, Phase = job.Phase, Automatic = job.Automatic };
                if (job.HasCurrent) progress.Current = job.Current;
                if (job.HasTotal) progress.Total = job.Total;
                if (job.HasMessage) progress.Message = job.Message;
                _jobs[job.Id] = progress;
            }
            // Progress that arrived while the snapshot was in flight is newer than it.
            foreach (var (id, progress) in live) _jobs[id] = progress;
            UpdateJob();
            var events = _updateEvents;
            var update = await Session.Daemon.Api.GetUpdateStatusAsync(new GetUpdateStatusRequest(), cancellationToken: Session.Lifetime);
            if (generation != _seedGeneration || !Session.Daemon.Connected) return;
            if (events == _updateEvents) ShowUpdate(update);
        }
        catch (RpcException)
        {
        }
    }

    private void OnProgress(JobProgress progress)
    {
        _jobs[progress.Id] = progress;
        UpdateJob();
    }

    private void OnEnded(JobFinished finished)
    {
        _jobs.Remove(finished.Id);
        _endedDuringSeed.Add(finished.Id);
        UpdateJob();
        if (!finished.Ok && finished.Error is { } error && !error.Message.Contains("cancel", StringComparison.OrdinalIgnoreCase))
            Session.Notify($"{JobName(finished.Kind)} failed: {error.Message}", InfoBarSeverity.Error);
        else if (finished.Ok && !finished.Automatic && finished.Kind is JobKind.Download or JobKind.UrlDownload)
            Session.Notify("Downloads finished", InfoBarSeverity.Success);
    }

    private static string JobName(JobKind kind) => kind switch
    {
        JobKind.Scan => "Scanning your music",
        JobKind.LibrarySync => "Syncing your library",
        JobKind.FavoritesSync => "Syncing favorites",
        JobKind.PlaylistSync => "Syncing playlists",
        JobKind.Download or JobKind.UrlDownload => "Downloading",
        JobKind.AudioRip => "Ripping a CD",
        _ => "Working",
    };

    private void UpdateJob()
    {
        var job = _jobs.Values.OrderBy(entry => entry.Kind is JobKind.Download or JobKind.UrlDownload ? 0 : 1).FirstOrDefault();
        _job.IsOpen = job is not null;
        if (job is null) return;
        var others = _jobs.Count - 1;
        _job.Title = JobName(job.Kind);
        var count = job.HasCurrent ? job.HasTotal ? $"{job.Current:N0} of {job.Total:N0}" : $"{job.Current:N0}" : null;
        _job.Message = Format.Join(job.HasMessage ? job.Message : job.Phase, count, others > 0 ? $"and {others} more" : null);
        _jobProgress.IsIndeterminate = !(job.HasTotal && job.Total > 0 && job.HasCurrent);
        if (!_jobProgress.IsIndeterminate)
        {
            _jobProgress.Maximum = job.Total;
            _jobProgress.Value = job.Current;
        }
    }

    private string? ErrorKey()
    {
        var state = Session.Daemon.State;
        return state?.Error is { } error ? $"{state.Row?.Key}|{error.Message}" : null;
    }

    private void UpdateError()
    {
        var key = ErrorKey();
        // Playback recovered: a later failure, even the same one, is a new occurrence to show.
        if (key is null) _dismissedError = null;
        var message = Session.Daemon.State?.Error?.Message;
        var show = key is not null && key != _dismissedError && !string.IsNullOrEmpty(message);
        _error.Message = message ?? "";
        _error.IsOpen = show;
    }

    private void UpdateOffline() =>
        _offline.IsOpen = Session.Daemon.Connected && Session.Network is { } network && network.OfflineMode != OfflineMode.Off;

    private void ShowUpdate(UpdateStatus status)
    {
        _updateStatus = status;
        _update.ActionButton = null;
        switch (status.StateCase)
        {
            case UpdateStatus.StateOneofCase.Available:
                _update.Severity = InfoBarSeverity.Success;
                _update.Title = $"Kopuz {status.Available.Version} is available";
                _update.Message = status.Available.Installable ? "Install it now; Kopuz restarts when it's done." : "Download it from the release page.";
                var action = new Button { Content = status.Available.Installable ? "Install" : "Release page" };
                action.Click += async (_, _) =>
                {
                    if (_updateStatus?.Available is not { } available) return;
                    if (available.Installable)
                        await Session.Try(token => Session.Daemon.Api.InstallUpdateAsync(
                            new InstallUpdateRequest { AppPid = (uint)Environment.ProcessId }, cancellationToken: token).ResponseAsync);
                    else if (Uri.TryCreate(available.ReleaseUrl, UriKind.Absolute, out var url) && url.Scheme is "http" or "https")
                        await Windows.System.Launcher.LaunchUriAsync(url);
                };
                _update.ActionButton = action;
                _update.IsOpen = true;
                break;
            case UpdateStatus.StateOneofCase.Downloading:
                var done = status.Downloading;
                _update.Severity = InfoBarSeverity.Informational;
                _update.Title = $"Downloading Kopuz {done.Version}";
                _update.Message = done.HasTotal && done.Total > 0 ? $"{done.Done * 100 / done.Total}%" : "";
                _update.IsOpen = true;
                break;
            case UpdateStatus.StateOneofCase.Ready:
                _update.Severity = InfoBarSeverity.Success;
                _update.Title = "Update ready";
                _update.Message = "Kopuz is restarting to finish updating.";
                _update.IsOpen = true;
                Session.Window.QuitForUpdate();
                break;
            case UpdateStatus.StateOneofCase.Failed:
                _update.Severity = InfoBarSeverity.Warning;
                _update.Title = $"Couldn't install Kopuz {status.Failed.Version}";
                _update.Message = "Download it from the release page instead.";
                var page = new Button { Content = "Release page" };
                page.Click += async (_, _) =>
                {
                    if (Uri.TryCreate(status.Failed.ReleaseUrl, UriKind.Absolute, out var url) && url.Scheme is "http" or "https") await Windows.System.Launcher.LaunchUriAsync(url);
                };
                _update.ActionButton = page;
                _update.IsOpen = true;
                break;
            default:
                _update.IsOpen = false;
                break;
        }
    }
}
