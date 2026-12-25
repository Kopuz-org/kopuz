using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Controls;

/// <summary>
/// The strip above every page: a running scan, sync or download with its progress and a Stop button, a playback
/// error, offline/network status with the way back, and an available update.
/// </summary>
public sealed class Banners : StackPanel
{
    private readonly Dictionary<string, JobProgress> _jobs = new(StringComparer.Ordinal);
    private readonly InfoBar _job = new() { IsClosable = false, Severity = InfoBarSeverity.Informational };
    private readonly ProgressBar _jobProgress = new() { Margin = new Thickness(0, 0, 0, 10) };
    private readonly Button _jobStop = new() { Content = WireText.T("Stop") };
    private readonly InfoBar _error = new() { Severity = InfoBarSeverity.Error, Title = WireText.T("Playback stopped") };
    private readonly InfoBar _offline = new() { Severity = InfoBarSeverity.Warning, IsClosable = false };
    private readonly InfoBar _update = new() { Severity = InfoBarSeverity.Success };
    private readonly ProgressBar _updateProgress = new() { Margin = new Thickness(0, 0, 0, 10), Minimum = 0, Maximum = 100 };
    private string? _dismissedError;
    private string? _dismissedUpdateVersion;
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
        _update.Closed += (_, args) =>
        {
            if (args.Reason == InfoBarCloseReason.CloseButton && _updateStatus?.StateCase == UpdateStatus.StateOneofCase.Available)
                _dismissedUpdateVersion = _updateStatus.Available.Version;
        };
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
                foreach (InfoBar bar in Children) bar.IsOpen = false;
            }
        };
    }

    public void Resync()
    {
        if (Session.Daemon.Connected) _ = SeedAsync();
        UpdateError();
        UpdateOffline();
    }

    public void RefreshLanguage()
    {
        _jobStop.Content = WireText.T("Stop");
        _error.Title = WireText.T("Playback stopped");
        UpdateJob();
        UpdateOffline();
        if (_updateStatus is not null) ShowUpdate(_updateStatus);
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
            foreach (var (id, progress) in live) _jobs[id] = progress;
            UpdateJob();
            var events = _updateEvents;
            var update = await Session.Daemon.Api.GetUpdateStatusAsync(new GetUpdateStatusRequest(), cancellationToken: Session.Lifetime);
            if (generation != _seedGeneration || !Session.Daemon.Connected) return;
            if (events == _updateEvents) ShowUpdate(update);
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException)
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

    private static string JobName(JobKind kind) => WireText.T(kind switch
    {
        JobKind.Scan => "Scanning your music",
        JobKind.LibrarySync => "Syncing your library",
        JobKind.FavoritesSync => "Syncing favorites",
        JobKind.PlaylistSync => "Syncing playlists",
        JobKind.Download or JobKind.UrlDownload => "Downloading",
        JobKind.AudioRip => "Ripping a CD",
        _ => "Working",
    });

    private void UpdateJob()
    {
        var job = _jobs.Values.OrderBy(entry => entry.Kind is JobKind.Download or JobKind.UrlDownload ? 0 : 1).FirstOrDefault();
        _job.IsOpen = job is not null;
        if (job is null)
        {
            _jobProgress.IsIndeterminate = false;
            return;
        }
        var others = _jobs.Count - 1;
        _job.Title = JobName(job.Kind);
        var count = job.HasCurrent ? job.HasTotal ? $"{job.Current:N0} / {job.Total:N0}" : $"{job.Current:N0}" : null;
        _job.Message = Format.Join(job.HasMessage ? job.Message : job.Phase, count, others > 0 ? $"+{others}" : null);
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
        if (key is null) _dismissedError = null;
        var message = Session.Daemon.State?.Error?.Message;
        var show = key is not null && key != _dismissedError && !string.IsNullOrEmpty(message);
        _error.Message = message ?? "";
        _error.IsOpen = show;
    }

    private void UpdateOffline()
    {
        if (!Session.Daemon.Connected || Session.Network is not { } network)
        {
            _offline.IsOpen = false;
            return;
        }

        if (network.OfflineMode != OfflineMode.Off)
        {
            _offline.Severity = InfoBarSeverity.Warning;
            _offline.Title = WireText.T(network.InternetDown ? "No internet connection" : "You're offline");
            _offline.Message = WireText.T("Kopuz plays only what's downloaded or cached until you go back online.");
            var online = new Button { Content = WireText.T("Go online") };
            online.Click += async (_, _) =>
            {
                online.IsEnabled = false;
                await Session.Try(token => Session.Daemon.Api.SetOfflineAsync(new SetOfflineRequest { Offline = false }, cancellationToken: token).ResponseAsync);
                await Session.RefreshAsync();
                online.IsEnabled = true;
            };
            _offline.ActionButton = online;
            _offline.IsOpen = true;
            return;
        }

        if (network.InternetDown)
        {
            _offline.Severity = InfoBarSeverity.Warning;
            _offline.Title = WireText.T("No internet connection");
            _offline.Message = WireText.T("Only local and network sources are reachable right now.");
            _offline.ActionButton = null;
            _offline.IsOpen = true;
            return;
        }

        if (network.HasLeftSource && network.LeftSource.Length > 0 && Session.Sources.FirstOrDefault(s => s.Id == network.LeftSource && !s.Active) is { } back)
        {
            _offline.Severity = InfoBarSeverity.Informational;
            _offline.Title = WireText.T("Back online");
            _offline.Message = WireText.F("Switch back to { $source }?", back.Name);
            var switchBack = new Button { Content = WireText.T("Switch back") };
            switchBack.Click += async (_, _) =>
            {
                switchBack.IsEnabled = false;
                if (await Session.Try(token => Session.Daemon.Api.SelectSourceAsync(new SourceId { Id = back.Id }, cancellationToken: token).ResponseAsync))
                {
                    Art.Clear();
                    await Session.RefreshAsync();
                }
                switchBack.IsEnabled = true;
            };
            _offline.ActionButton = switchBack;
            _offline.IsOpen = true;
            return;
        }

        _offline.IsOpen = false;
    }

    private static async Task LaunchExternalAsync(string rawUrl)
    {
        if (!Uri.TryCreate(rawUrl, UriKind.Absolute, out var url) || url.Scheme is not ("http" or "https")) return;
        try { await Windows.System.Launcher.LaunchUriAsync(url); }
        catch (Exception error) { Session.Notify(error.Message, InfoBarSeverity.Warning); }
    }

    private void ShowUpdate(UpdateStatus status)
    {
        _updateStatus = status;
        _update.ActionButton = null;
        _update.Content = null;
        switch (status.StateCase)
        {
            case UpdateStatus.StateOneofCase.Available:
                if (_dismissedUpdateVersion == status.Available.Version)
                {
                    _update.IsOpen = false;
                    return;
                }
                _update.Severity = InfoBarSeverity.Success;
                _update.IsClosable = true;
                _update.Title = $"Kopuz {status.Available.Version} {WireText.T("is available")}";
                _update.Message = WireText.T(status.Available.Installable ? "Install it now; Kopuz restarts when it's done." : "Download it from the release page.");
                var action = new Button { Content = WireText.T(status.Available.Installable ? "Install" : "Release page") };
                action.Click += async (_, _) =>
                {
                    if (_updateStatus?.Available is not { } available) return;
                    if (available.Installable)
                    {
                        action.IsEnabled = false;
                        await Session.Try(token => Session.Daemon.Api.InstallUpdateAsync(
                            new InstallUpdateRequest { AppPid = (uint)Environment.ProcessId }, cancellationToken: token).ResponseAsync);
                        action.IsEnabled = true;
                    }
                    else
                    {
                        await LaunchExternalAsync(available.ReleaseUrl);
                    }
                };
                _update.ActionButton = action;
                _update.IsOpen = true;
                break;
            case UpdateStatus.StateOneofCase.Downloading:
                var done = status.Downloading;
                _update.Severity = InfoBarSeverity.Informational;
                _update.IsClosable = false;
                _update.Title = $"{WireText.T("Downloading")} Kopuz {done.Version}";
                var pct = done.HasTotal && done.Total > 0 ? (double)(done.Done * 100 / done.Total) : (double?)null;
                _update.Message = pct is { } value ? $"{value:0}%" : "";
                _updateProgress.IsIndeterminate = pct is null;
                if (pct is { } p) _updateProgress.Value = p;
                _update.Content = _updateProgress;
                _update.IsOpen = true;
                break;
            case UpdateStatus.StateOneofCase.Ready:
                _update.Severity = InfoBarSeverity.Success;
                _update.IsClosable = false;
                _update.Title = WireText.T("Update ready");
                _update.Message = WireText.T("Kopuz is restarting to finish updating.");
                _update.IsOpen = true;
                Session.Window.QuitForUpdate();
                break;
            case UpdateStatus.StateOneofCase.Failed:
                _update.Severity = InfoBarSeverity.Warning;
                _update.IsClosable = true;
                _update.Title = $"{WireText.T("Couldn't install")} Kopuz {status.Failed.Version}";
                _update.Message = WireText.T("Try again or download it from the release page.");
                var page = new HyperlinkButton { Content = WireText.T("Release page"), Padding = new Thickness(0) };
                page.Click += async (_, _) => await LaunchExternalAsync(status.Failed.ReleaseUrl);
                if (status.Failed.Installable)
                {
                    var retry = new Button { Content = WireText.T("Retry") };
                    retry.Click += async (_, _) =>
                    {
                        retry.IsEnabled = false;
                        await Session.Try(token => Session.Daemon.Api.InstallUpdateAsync(
                            new InstallUpdateRequest { AppPid = (uint)Environment.ProcessId }, cancellationToken: token).ResponseAsync);
                        retry.IsEnabled = true;
                    };
                    _update.ActionButton = retry;
                    _update.Content = page;
                }
                else
                {
                    var releaseBtn = new Button { Content = WireText.T("Release page") };
                    releaseBtn.Click += async (_, _) => await LaunchExternalAsync(status.Failed.ReleaseUrl);
                    _update.ActionButton = releaseBtn;
                    _update.Content = null;
                }
                _update.IsOpen = true;
                break;
            default:
                _updateProgress.IsIndeterminate = false;
                _update.IsOpen = false;
                break;
        }
    }
}
