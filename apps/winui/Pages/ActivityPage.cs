using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Pages;

/// <summary>Background tasks with progress, downloads, and the last 30 days of listening.</summary>
public sealed partial class ActivityPage : KopuzPage
{
    private readonly SelectorBar _tabs = new() { Margin = new Thickness(24, 8, 24, 0) };
    private readonly ContentPresenter _body = new() { HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch };
    private readonly DispatcherQueueTimer _refresh;
    private string _tab = "Tasks";
    private bool _choosing;
    private object? _applied;

    public ActivityPage()
    {
        foreach (var (label, tag) in new[] { ("Tasks", "Tasks"), ("Downloads", "Downloads"), ("Listening history", "Listening") })
            _tabs.Items.Add(new SelectorBarItem { Text = label, Tag = tag });
        _tabs.SelectionChanged += (sender, _) =>
        {
            if (_choosing || sender.SelectedItem?.Tag is not string tag) return;
            _tab = tag;
            Reload();
        };
        _refresh = DispatcherQueue.CreateTimer();
        _refresh.Interval = TimeSpan.FromMilliseconds(500);
        _refresh.IsRepeating = false;
        _refresh.Tick += (_, _) => { if (_tab == "Tasks") Reload(); };
        Loaded += (_, _) => Session.Daemon.JobsChanged += OnJobsChanged;
        Unloaded += (_, _) => Session.Daemon.JobsChanged -= OnJobsChanged;

        var title = new TextBlock { Text = "Activity", Style = (Style)Application.Current.Resources["PageTitle"], Margin = new Thickness(36, 28, 36, 0) };
        var root = new Grid();
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition());
        Grid.SetRow(_tabs, 1);
        Grid.SetRow(_body, 2);
        root.Children.Add(title);
        root.Children.Add(_tabs);
        root.Children.Add(_body);
        Content = root;
    }

    public override string? Section => "Activity";

    private void OnJobsChanged()
    {
        if (!_refresh.IsRunning) _refresh.Start();
    }

    protected override void ShowDisconnected() => _body.Content = Disconnected();

    protected override async Task LoadAsync(CancellationToken token)
    {
        if (!ReferenceEquals(_applied, Parameter))
        {
            _applied = Parameter;
            if (Parameter is string requested && requested is "Tasks" or "Downloads" or "Listening") _tab = requested;
        }
        _choosing = true;
        _tabs.SelectedItem = _tabs.Items.First(item => (string)item.Tag == _tab);
        _choosing = false;
        _body.Content = _tab switch
        {
            "Downloads" => await DownloadsAsync(token),
            "Listening" => await ListeningAsync(token),
            _ => await TasksAsync(token),
        };
    }

    private async Task<UIElement> TasksAsync(CancellationToken token)
    {
        var jobs = await Session.Daemon.Api.GetJobsAsync(new GetJobsRequest(), cancellationToken: token);
        var list = new StackPanel { Spacing = 6, Padding = new Thickness(36, 16, 36, 32) };
        var capabilities = Session.Capabilities;
        if (capabilities.ScanFolders || capabilities.Sync)
        {
            var refresh = new Button { Content = capabilities.ScanFolders ? "Scan music folders now" : "Sync library now", Margin = new Thickness(0, 0, 0, 10) };
            refresh.Click += (_, _) => _ = Actions.RefreshLibraryAsync();
            list.Children.Add(refresh);
        }
        var ordered = jobs.Jobs.OrderBy(job => job.State == JobState.Running ? 0 : 1).ToList();
        foreach (var job in ordered) list.Children.Add(JobCard(job));
        if (ordered.Count == 0)
            list.Children.Add(Message("", "All quiet", "Scans, syncs and downloads show their progress here."));
        return new ScrollViewer { HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Content = list };
    }

    private static UIElement JobCard(JobStatus job)
    {
        var name = job.Kind switch
        {
            JobKind.Scan => "Scanning music folders",
            JobKind.LibrarySync => "Syncing library",
            JobKind.FavoritesSync => "Syncing favorites",
            JobKind.PlaylistSync => "Syncing playlists",
            JobKind.Download or JobKind.UrlDownload => "Downloading",
            JobKind.AudioRip => "Ripping an audio CD",
            _ => "Background task",
        };
        var running = job.State == JobState.Running;
        var detail = job.HasMessage ? job.Message : running && job.Phase.Length > 0 ? job.Phase : job.State switch
        {
            JobState.Finished => "Done",
            JobState.Failed => job.Error?.Message ?? "Failed",
            JobState.Cancelled => "Cancelled",
            _ => job.State.ToString(),
        };
        var progress = new ProgressBar
        {
            IsIndeterminate = running && !(job.HasTotal && job.Total > 0),
            Maximum = job.HasTotal && job.Total > 0 ? job.Total : 1,
            Value = job.HasCurrent ? job.Current : 0,
            Visibility = running ? Visibility.Visible : Visibility.Collapsed,
            ShowError = job.State == JobState.Failed,
        };
        var count = running && job.HasCurrent ? job.HasTotal ? $"{job.Current:N0} of {job.Total:N0}" : $"{job.Current:N0}" : "";
        var glyph = running ? "" : job.State == JobState.Failed ? "" : "";
        var grid = new Grid { ColumnSpacing = 16 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.Children.Add(new FontIcon { Glyph = glyph, FontSize = 20, VerticalAlignment = VerticalAlignment.Center });
        var text = new StackPanel { Spacing = 4 };
        text.Children.Add(new TextBlock { Text = name, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
        text.Children.Add(new TextBlock { Text = Format.Join(detail, count), Style = (Style)Application.Current.Resources["Secondary"], TextWrapping = TextWrapping.Wrap });
        text.Children.Add(progress);
        Grid.SetColumn(text, 1);
        grid.Children.Add(text);
        if (running)
        {
            var cancel = new Button { Content = "Stop", VerticalAlignment = VerticalAlignment.Center };
            cancel.Click += async (_, _) =>
            {
                cancel.IsEnabled = false;
                // A Stop that did not reach the daemon leaves the job running, so it stays available.
                if (!await Session.Try(token => Session.Daemon.Api.CancelJobAsync(new JobId { Id = job.Id }, cancellationToken: token).ResponseAsync))
                    cancel.IsEnabled = true;
            };
            Grid.SetColumn(cancel, 2);
            grid.Children.Add(cancel);
        }
        return new Border { Style = (Style)Application.Current.Resources["Card"], Child = grid };
    }

    private async Task<UIElement> DownloadsAsync(CancellationToken token)
    {
        if (!Session.Capabilities.Downloads)
            return Message("", "Downloads aren't available", "This music source doesn't offer downloads for offline listening.");
        var downloads = await Session.Daemon.Api.GetDownloadsAsync(new GetDownloadsRequest(), cancellationToken: token);
        if (downloads.Keys.Count == 0)
            return Message("", "No downloads", "Choose Download from a song's menu to keep it for offline listening.");
        // Every download is listed, read a page of keys at a time.
        var set = Track(new TrackSet(TrackColumns.Library));
        foreach (var chunk in downloads.Keys.Chunk(500))
        {
            var request = new TracksByKeysRequest();
            request.Keys.AddRange(chunk);
            var tracks = await Session.Daemon.Api.GetTracksByKeysAsync(request, cancellationToken: token);
            token.ThrowIfCancellationRequested();
            foreach (var track in tracks.Items) set.Add(track);
        }
        return TrackList(set, $"{Format.Count(downloads.Keys.Count, "song")} kept for offline listening");
    }

    private async Task<UIElement> ListeningAsync(CancellationToken token)
    {
        var stats = await Session.Daemon.Api.GetListeningStatsAsync(new ListeningStatsRequest { Days = 30 }, cancellationToken: token);
        if (stats.Plays == 0)
            return Message("", "No listening history yet", "Play some music and your last 30 days show up here.");
        var request = new TracksByKeysRequest();
        request.Keys.AddRange(stats.Tracks.Take(100).Select(track => track.Key));
        var tracks = await Session.Daemon.Api.GetTracksByKeysAsync(request, cancellationToken: token);
        var plays = stats.Tracks.ToDictionary(track => track.Key, track => track.Plays, StringComparer.Ordinal);
        var set = Track(new TrackSet(TrackColumns.Library));
        foreach (var track in tracks.Items)
            set.Add(track, trailing: plays.TryGetValue(track.Key, out var count) ? Format.Count(count, "play") : null);
        var hours = stats.Seconds / 3600.0;
        return TrackList(set, Format.Join("Last 30 days", Format.Count(stats.Plays, "play"),
            hours >= 1 ? $"{hours:0.#} hours listened" : $"{stats.Seconds / 60} minutes listened"));
    }

    private static UIElement TrackList(TrackSet set, string summary)
    {
        var list = new ListView
        {
            SelectionMode = ListViewSelectionMode.Extended,
            ItemContainerStyle = (Style)Application.Current.Resources["TrackListItem"],
            ItemTemplate = (DataTemplate)Application.Current.Resources["TrackTemplate"],
            ItemsSource = set.Items,
            Header = new TextBlock { Text = summary, Style = (Style)Application.Current.Resources["Secondary"], Margin = new Thickness(36, 12, 36, 8) },
            Padding = new Thickness(0, 0, 0, 24),
        };
        return list;
    }
}
