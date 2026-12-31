using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Navigation;
using Windows.System;
using Page = Kopuz.V1.Page;

namespace Kopuz.Pages;

/// <summary>Background tasks with progress, downloads, chronological listening history, and listening recaps.</summary>
public sealed partial class ActivityPage : KopuzPage
{
    private readonly SelectorBar _tabs = new() { Margin = new Thickness(24, 8, 24, 0) };
    private readonly ContentPresenter _body = new() { HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch };
    private readonly Microsoft.UI.Dispatching.DispatcherQueueTimer _refresh;
    private string _tab = "Tasks";
    private bool _listeningMostPlayed;
    private uint? _recapDays = 30;
    private bool _choosing;
    private object? _applied;
    private bool _subscribed;

    // Live in-place job card tracking so progress ticks don't rebuild the scroll view every 500ms.
    private readonly Dictionary<string, JobCardView> _jobCards = new(StringComparer.Ordinal);
    private readonly List<string> _jobOrder = [];
    private StackPanel? _tasksList;

    private sealed class JobCardView
    {
        public required FontIcon Glyph;
        public required TextBlock Detail;
        public required ProgressBar Progress;
        public required Button Cancel;
    }

    public ActivityPage()
    {
        foreach (var (label, tag) in new[] { ("Tasks", "Tasks"), ("Downloads", "Downloads"), ("Listening history", "Listening"), ("Recap", "Recap") })
            _tabs.Items.Add(new SelectorBarItem { Text = WireText.T(label), Tag = tag });
        _tabs.SelectionChanged += (sender, _) =>
        {
            if (_choosing || sender.SelectedItem?.Tag is not string tag) return;
            _tab = tag;
            Reload();
        };
        _refresh = DispatcherQueue.CreateTimer();
        _refresh.Interval = TimeSpan.FromMilliseconds(450);
        _refresh.IsRepeating = false;
        _refresh.Tick += async (_, _) =>
        {
            if (!IsActivePage) return;
            if (_tab == "Tasks") await RefreshJobsInPlaceAsync();
            else if (_tab == "Downloads") Reload();
        };
        Loaded += (_, _) =>
        {
            if (_subscribed) return;
            _subscribed = true;
            Session.Daemon.JobsChanged += OnJobsChanged;
            Session.Daemon.JobEnded += OnJobEnded;
        };
        Unloaded += (_, _) =>
        {
            _refresh.Stop();
            if (!_subscribed) return;
            _subscribed = false;
            Session.Daemon.JobsChanged -= OnJobsChanged;
            Session.Daemon.JobEnded -= OnJobEnded;
        };

        var title = new TextBlock { Text = WireText.T("Activity"), Style = (Style)Application.Current.Resources["PageTitle"], Margin = new Thickness(36, 28, 36, 0) };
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

    protected override IReadOnlyList<Table> WatchedTables => _tab switch
    {
        "Downloads" => [Table.Tracks],
        "Listening" or "Recap" => [Table.Recents],
        _ => [],
    };

    protected override void OnNavigatedFrom(NavigationEventArgs args)
    {
        _refresh.Stop();
        base.OnNavigatedFrom(args);
    }

    private void OnJobsChanged()
    {
        if (_tab == "Tasks" && !_refresh.IsRunning) _refresh.Start();
    }

    private void OnJobEnded(JobFinished finished)
    {
        if ((_tab == "Tasks" || (_tab == "Downloads" && finished.Kind is JobKind.Download or JobKind.UrlDownload)) && !_refresh.IsRunning)
            _refresh.Start();
    }

    protected override void ShowDisconnected()
    {
        _jobCards.Clear();
        _jobOrder.Clear();
        _tasksList = null;
        _body.Content = Disconnected();
    }

    protected override void ShowError(RpcException error)
    {
        _jobCards.Clear();
        _jobOrder.Clear();
        _tasksList = null;
        _body.Content = Message("\uE783", "Something went wrong", Session.DescribeError(error), ("Try again", Reload, true));
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        if (!ReferenceEquals(_applied, Parameter))
        {
            _applied = Parameter;
            if (Parameter is string requested && requested is "Tasks" or "Downloads" or "Listening" or "Recap") _tab = requested;
        }
        _choosing = true;
        _tabs.SelectedItem = _tabs.Items.First(item => (string)item.Tag == _tab);
        _choosing = false;
        _jobCards.Clear();
        _jobOrder.Clear();
        _tasksList = null;
        var content = _tab switch
        {
            "Downloads" => await DownloadsAsync(token),
            "Listening" => await ListeningAsync(token),
            "Recap" => await RecapAsync(token),
            _ => await TasksAsync(token),
        };
        token.ThrowIfCancellationRequested();
        _body.Content = content;
    }

    private async Task RefreshJobsInPlaceAsync()
    {
        if (!Session.Daemon.Connected || _tasksList is null) return;
        try
        {
            var jobs = await Session.Daemon.Api.GetJobsAsync(new GetJobsRequest(), cancellationToken: Session.Lifetime);
            if (_tab != "Tasks" || _tasksList is null) return;
            var ordered = jobs.Jobs.OrderBy(job => job.State == JobState.Running ? 0 : 1).ToList();
            if (ordered.Count == _jobOrder.Count && ordered.Select(j => j.Id).SequenceEqual(_jobOrder, StringComparer.Ordinal))
            {
                foreach (var job in ordered) UpdateJobCard(_jobCards[job.Id], job);
                return;
            }
            Reload();
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException)
        {
        }
    }

    private async Task<UIElement> TasksAsync(CancellationToken token)
    {
        var jobs = await Session.Daemon.Api.GetJobsAsync(new GetJobsRequest(), cancellationToken: token);
        var list = new StackPanel { Spacing = 6, Padding = new Thickness(36, 16, 36, 32) };
        _tasksList = list;
        var capabilities = Session.Capabilities;
        if (capabilities.ScanFolders || capabilities.Sync)
        {
            var refresh = new Button { Content = WireText.T(capabilities.ScanFolders ? "Scan music folders now" : "Sync library now"), Margin = new Thickness(0, 0, 0, 10) };
            refresh.Click += (_, _) => _ = Actions.RefreshLibraryAsync();
            list.Children.Add(refresh);
        }
        var ordered = jobs.Jobs.OrderBy(job => job.State == JobState.Running ? 0 : 1).ToList();
        foreach (var job in ordered) list.Children.Add(JobCard(job));
        if (ordered.Count == 0)
            list.Children.Add(Message("\uE9D9", "All quiet", "Scans, syncs and downloads show their progress here."));
        return new ScrollViewer { HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Content = list };
    }

    private UIElement JobCard(JobStatus job)
    {
        var name = WireText.T(job.Kind switch
        {
            JobKind.Scan => "Scanning music folders",
            JobKind.LibrarySync => "Syncing library",
            JobKind.FavoritesSync => "Syncing favorites",
            JobKind.PlaylistSync => "Syncing playlists",
            JobKind.Download or JobKind.UrlDownload => "Downloading",
            JobKind.AudioRip => "Ripping an audio CD",
            _ => "Background job",
        });
        var glyph = new FontIcon { FontSize = 20, VerticalAlignment = VerticalAlignment.Center };
        var detail = UiText.Skip(new TextBlock { Style = (Style)Application.Current.Resources["Secondary"], TextWrapping = TextWrapping.Wrap });
        var progress = new ProgressBar();
        var cancel = new Button { Content = WireText.T("Stop"), VerticalAlignment = VerticalAlignment.Center };
        cancel.Click += async (_, _) =>
        {
            cancel.IsEnabled = false;
            if (!await Session.Try(token => Session.Daemon.Api.CancelJobAsync(new JobId { Id = job.Id }, cancellationToken: token).ResponseAsync))
                cancel.IsEnabled = true;
        };

        var view = new JobCardView { Glyph = glyph, Detail = detail, Progress = progress, Cancel = cancel };
        UpdateJobCard(view, job);
        _jobCards[job.Id] = view;
        _jobOrder.Add(job.Id);

        var grid = new Grid { ColumnSpacing = 16 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.Children.Add(glyph);
        var text = new StackPanel { Spacing = 4 };
        text.Children.Add(new TextBlock { Text = name, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
        text.Children.Add(detail);
        text.Children.Add(progress);
        Grid.SetColumn(text, 1);
        grid.Children.Add(text);
        Grid.SetColumn(cancel, 2);
        grid.Children.Add(cancel);
        return new Border { Style = (Style)Application.Current.Resources["Card"], Child = grid };
    }

    private static void UpdateJobCard(JobCardView view, JobStatus job)
    {
        var running = job.State == JobState.Running;
        var detail = job.HasMessage ? job.Message : running && job.Phase.Length > 0 ? job.Phase : WireText.T(job.State switch
        {
            JobState.Finished => "Done",
            JobState.Failed => job.Error?.Message ?? "Failed",
            JobState.Cancelled => "Cancelled",
            _ => job.State.ToString(),
        });
        var count = running && job.HasCurrent ? job.HasTotal ? $"{job.Current:N0} / {job.Total:N0}" : $"{job.Current:N0}" : "";
        view.Glyph.Glyph = running ? "\uE895" : job.State == JobState.Failed ? "\uE783" : "\uE73E";
        view.Detail.Text = Format.Join(detail, count);
        view.Progress.IsIndeterminate = running && !(job.HasTotal && job.Total > 0);
        view.Progress.Maximum = job.HasTotal && job.Total > 0 ? job.Total : 1;
        view.Progress.Value = job.HasCurrent ? job.Current : 0;
        view.Progress.Visibility = running ? Visibility.Visible : Visibility.Collapsed;
        view.Progress.ShowError = job.State == JobState.Failed;
        view.Cancel.Visibility = running ? Visibility.Visible : Visibility.Collapsed;
    }

    private async Task<UIElement> DownloadsAsync(CancellationToken token)
    {
        if (!Session.Capabilities.Downloads)
            return Message("\uE896", "Downloads aren't available", "This music source doesn't offer downloads for offline listening.");
        var downloads = await Session.Daemon.Api.GetDownloadsAsync(new GetDownloadsRequest(), cancellationToken: token);
        if (downloads.Keys.Count == 0)
            return Message("\uE896", "No downloads", "Choose Download from a song's menu to keep it for offline listening.");
        var set = Track(new TrackSet(TrackColumns.Library));
        foreach (var chunk in downloads.Keys.Chunk(500))
        {
            var request = new TracksByKeysRequest();
            request.Keys.AddRange(chunk);
            var tracks = await Session.Daemon.Api.GetTracksByKeysAsync(request, cancellationToken: token);
            token.ThrowIfCancellationRequested();
            foreach (var track in tracks.Items) set.Add(track);
        }
        return TrackList(set, $"{Format.Count(downloads.Keys.Count, "song")} {WireText.T("kept for offline listening")}");
    }

    private async Task<UIElement> ListeningAsync(CancellationToken token)
    {
        var toggleRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Margin = new Thickness(36, 12, 36, 4) };
        var recentBtn = new Button
        {
            Content = WireText.T("Recent plays"),
            Style = !_listeningMostPlayed ? (Style)Application.Current.Resources["AccentButtonStyle"] : (Style)Application.Current.Resources["DefaultButtonStyle"],
        };
        recentBtn.Click += (_, _) => { if (_listeningMostPlayed) { _listeningMostPlayed = false; Reload(); } };
        var topBtn = new Button
        {
            Content = WireText.T("Most played (30 days)"),
            Style = _listeningMostPlayed ? (Style)Application.Current.Resources["AccentButtonStyle"] : (Style)Application.Current.Resources["DefaultButtonStyle"],
        };
        topBtn.Click += (_, _) => { if (!_listeningMostPlayed) { _listeningMostPlayed = true; Reload(); } };
        toggleRow.Children.Add(recentBtn);
        toggleRow.Children.Add(topBtn);

        if (!_listeningMostPlayed)
        {
            var recent = await Session.Daemon.Api.GetRecentTracksAsync(new Page { Limit = 100 }, cancellationToken: token);
            token.ThrowIfCancellationRequested();
            if (recent.Items.Count == 0)
            {
                return new StackPanel
                {
                    Children = { toggleRow, Message("\uE81C", "No listening history yet", "Play some music and your recent plays will show up here.") },
                };
            }
            var recentSet = Track(new TrackSet(TrackColumns.Library));
            foreach (var track in recent.Items) recentSet.Add(track);
            return TrackList(recentSet, Format.Count(recent.Items.Count, "song"), toggleRow);
        }

        var stats = await Session.Daemon.Api.GetListeningStatsAsync(new ListeningStatsRequest { Days = 30 }, cancellationToken: token);
        if (stats.Plays == 0)
        {
            return new StackPanel
            {
                Children = { toggleRow, Message("\uE81C", "No listening history yet", "Play some music and your last 30 days show up here.") },
            };
        }
        var request = new TracksByKeysRequest();
        request.Keys.AddRange(stats.Tracks.Take(100).Select(track => track.Key));
        var tracks = await Session.Daemon.Api.GetTracksByKeysAsync(request, cancellationToken: token);
        var plays = stats.Tracks.ToDictionary(track => track.Key, track => track.Plays, StringComparer.Ordinal);
        var set = Track(new TrackSet(TrackColumns.Library));
        foreach (var track in tracks.Items)
            set.Add(track, trailing: plays.TryGetValue(track.Key, out var count) ? Format.Count(count, "play") : null);
        var hours = stats.Seconds / 3600.0;
        return TrackList(set, Format.Join(WireText.T("Last 30 days"), Format.Count(stats.Plays, "play"),
            hours >= 1 ? $"{hours:0.#} {WireText.T("hours listened")}" : $"{stats.Seconds / 60} {WireText.T("minutes listened")}"), toggleRow);
    }

    private async Task<UIElement> RecapAsync(CancellationToken token)
    {
        var shownDays = _recapDays;
        var req = new ListeningStatsRequest();
        if (shownDays is { } days) req.Days = days;
        var stats = await Session.Daemon.Api.GetListeningStatsAsync(req, cancellationToken: token);
        token.ThrowIfCancellationRequested();

        var root = new StackPanel { Spacing = 20, Padding = new Thickness(36, 16, 36, 40) };
        var rangeRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        foreach (var (label, span) in new (string, uint?)[]
        {
            ("Today", 1), ("7 days", 7), ("30 days", 30), ("90 days", 90), ("1 year", 365), ("All time", null),
        })
        {
            var active = shownDays == span;
            var btn = new Button
            {
                Content = WireText.T(label),
                Style = active ? (Style)Application.Current.Resources["AccentButtonStyle"] : (Style)Application.Current.Resources["DefaultButtonStyle"],
            };
            btn.Click += (_, _) =>
            {
                _recapDays = span;
                Reload();
            };
            rangeRow.Children.Add(btn);
        }
        root.Children.Add(new ScrollViewer
        {
            Content = rangeRow,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Hidden,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollMode = ScrollMode.Disabled,
        });

        if (stats.Plays == 0)
        {
            root.Children.Add(Message("\uE81C", "No listening recap yet", "Play some music in this timeframe and your recap will appear here."));
            return new ScrollViewer { HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Content = root };
        }

        var hours = stats.Seconds / 3600.0;
        var timeText = hours >= 1 ? $"{hours:0.#} {WireText.T("hr")}" : $"{stats.Seconds / 60} {WireText.T("min")}";
        var summary = new Grid { ColumnSpacing = 12 };
        for (var i = 0; i < 4; i++) summary.ColumnDefinitions.Add(new ColumnDefinition());
        summary.Children.Add(StatCard("Plays", stats.Plays.ToString("N0"), 0));
        summary.Children.Add(StatCard("Listening time", timeText, 1));
        summary.Children.Add(StatCard("Top artist", stats.Artists.FirstOrDefault()?.Name ?? WireText.T("None"), 2, dataValue: true));
        summary.Children.Add(StatCard("Top album", stats.Albums.FirstOrDefault()?.Name ?? WireText.T("None"), 3, dataValue: true));
        root.Children.Add(summary);

        if (stats.Days.Count > 0)
        {
            var byDay = stats.Days.GroupBy(d => (long)d.Day).ToDictionary(group => group.Key, group => (uint)group.Sum(d => (long)d.Plays));
            var today = (long)Math.Floor((DateTimeOffset.UtcNow - DateTimeOffset.UnixEpoch).TotalDays);
            var firstDay = shownDays is { } span ? Math.Min(today - span + 1, byDay.Keys.Min()) : byDay.Keys.Min();
            var lastDay = Math.Max(today, byDay.Keys.Max());
            var totalDays = (int)Math.Max(1, lastDay - firstDay + 1);
            var bucketCount = Math.Min(totalDays, 30);
            var buckets = new List<(long Start, long End, uint Plays)>(bucketCount);
            for (var i = 0; i < bucketCount; i++)
            {
                var start = firstDay + (long)i * totalDays / bucketCount;
                var end = firstDay + (long)(i + 1) * totalDays / bucketCount - 1;
                if (end < start) end = start;
                uint plays = 0;
                for (var d = start; d <= end; d++)
                    if (byDay.TryGetValue(d, out var count)) plays += count;
                buckets.Add((start, end, plays));
            }
            var maxPlays = Math.Max(1u, buckets.Max(bucket => bucket.Plays));
            var chart = new Grid { Height = 96, ColumnSpacing = 4 };
            var activeFill = global::Kopuz.Theme.Brush("AccentFillColorDefaultBrush");
            var emptyFill = global::Kopuz.Theme.Brush("ControlFillColorSecondaryBrush");
            for (var i = 0; i < buckets.Count; i++)
            {
                chart.ColumnDefinitions.Add(new ColumnDefinition());
                var (start, end, plays) = buckets[i];
                var bar = new Microsoft.UI.Xaml.Shapes.Rectangle
                {
                    Height = plays == 0 ? 3 : Math.Max(6, 84.0 * plays / maxPlays),
                    RadiusX = 2,
                    RadiusY = 2,
                    VerticalAlignment = VerticalAlignment.Bottom,
                    Fill = plays == 0 ? emptyFill : activeFill,
                };
                var startLabel = DateTimeOffset.UnixEpoch.AddDays(start).ToString("MMM d");
                var date = start == end ? startLabel : $"{startLabel}–{DateTimeOffset.UnixEpoch.AddDays(end):MMM d}";
                var label = $"{date}: {Format.Count(plays, "play")}";
                ToolTipService.SetToolTip(bar, label);
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(bar, label);
                Grid.SetColumn(bar, i);
                chart.Children.Add(bar);
            }
            var axis = new Grid();
            axis.Children.Add(new TextBlock
            {
                Text = DateTimeOffset.UnixEpoch.AddDays(firstDay).ToString("MMM d"),
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                Foreground = global::Kopuz.Theme.Brush("TextFillColorTertiaryBrush"),
            });
            axis.Children.Add(new TextBlock
            {
                Text = DateTimeOffset.UnixEpoch.AddDays(lastDay).ToString("MMM d"),
                HorizontalAlignment = HorizontalAlignment.Right,
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                Foreground = global::Kopuz.Theme.Brush("TextFillColorTertiaryBrush"),
            });
            var chartHeader = new Grid();
            chartHeader.Children.Add(new TextBlock { Text = WireText.T("Daily activity"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
            chartHeader.Children.Add(new TextBlock
            {
                Text = $"{WireText.T("Peak")}: {Format.Count(maxPlays, "play")}",
                HorizontalAlignment = HorizontalAlignment.Right,
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
            });
            var chartCard = new Border
            {
                Style = (Style)Application.Current.Resources["Card"],
                Child = new StackPanel { Spacing = 8, Children = { chartHeader, chart, axis } },
            };
            root.Children.Add(chartCard);
        }

        if (stats.Tracks.Count > 0)
        {
            var topTracks = stats.Tracks.Take(10).ToList();
            var resolved = new Dictionary<string, TrackInfo>(StringComparer.Ordinal);
            var lookup = new TracksByKeysRequest();
            lookup.Keys.AddRange(topTracks.Select(track => track.Key));
            try
            {
                var tracks = await Session.Daemon.Api.GetTracksByKeysAsync(lookup, cancellationToken: token);
                token.ThrowIfCancellationRequested();
                foreach (var track in tracks.Items) resolved[track.Key] = track;
            }
            catch (RpcException)
            {
                token.ThrowIfCancellationRequested();
            }
            var panel = new StackPanel { Spacing = 8 };
            panel.Children.Add(new TextBlock { Text = WireText.T("Top songs"), Style = (Style)Application.Current.Resources["SectionTitle"] });
            foreach (var item in topTracks)
            {
                resolved.TryGetValue(item.Key, out var track);
                var title = item.Title.Length > 0 ? item.Title : track?.Title ?? "";
                var artist = item.Artist.Length > 0 ? item.Artist : track?.Artist ?? "";
                var playable = track is not null || item.Title.Length > 0;
                if (title.Length == 0)
                {
                    title = WireText.T("Unavailable track");
                    artist = artist.Length > 0 ? artist : WireText.T("This song is no longer in your library.");
                }
                var row = new Grid { ColumnSpacing = 12 };
                row.ColumnDefinitions.Add(new ColumnDefinition());
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                var info = new StackPanel { Spacing = 2 };
                info.Children.Add(UiText.Skip(new TextBlock { Text = title, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], TextTrimming = TextTrimming.CharacterEllipsis }));
                info.Children.Add(UiText.Skip(new TextBlock { Text = artist, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"), TextTrimming = TextTrimming.CharacterEllipsis }));
                var right = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, VerticalAlignment = VerticalAlignment.Center };
                right.Children.Add(new TextBlock { Text = Format.Count(item.Plays, "play"), Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"), VerticalAlignment = VerticalAlignment.Center });
                if (playable)
                {
                    var play = new Button { Style = (Style)Application.Current.Resources["SubtleButton"], Padding = new Thickness(8), Content = new FontIcon { Glyph = "\uF5B0", FontSize = 12 } };
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(play, $"Play {title}");
                    var trackKey = item.Key;
                    play.Click += (_, _) => Session.Daemon.Play(new QueueContext { Tracks = new QueueContext.Types.TrackKeys { Keys = { trackKey } } });
                    right.Children.Add(play);
                }
                Grid.SetColumn(right, 1);
                row.Children.Add(info);
                row.Children.Add(right);
                panel.Children.Add(new Border { Style = (Style)Application.Current.Resources["Card"], Padding = new Thickness(12, 8, 12, 8), Child = row });
            }
            root.Children.Add(panel);
        }

        var cols = new Grid { ColumnSpacing = 16 };
        cols.ColumnDefinitions.Add(new ColumnDefinition());
        cols.ColumnDefinitions.Add(new ColumnDefinition());
        if (stats.Artists.Count > 0)
        {
            var artists = RankedSection("Top artists", stats.Artists.Take(10),
                item => Session.Navigate(typeof(SearchPage), item.Name));
            Grid.SetColumn(artists, 0);
            cols.Children.Add(artists);
        }
        if (stats.Albums.Count > 0)
        {
            var albums = RankedSection("Top albums", stats.Albums.Take(10),
                item => Session.Navigate(typeof(SearchPage), item.Name));
            Grid.SetColumn(albums, 1);
            cols.Children.Add(albums);
        }
        if (cols.Children.Count > 0) root.Children.Add(cols);

        return new ScrollViewer { HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Content = root };
    }

    private static Border StatCard(string label, string value, int col, bool dataValue = false)
    {
        var valBlock = new TextBlock { Text = value, Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"], TextTrimming = TextTrimming.CharacterEllipsis };
        if (dataValue) UiText.Skip(valBlock);
        var card = new Border
        {
            Style = (Style)Application.Current.Resources["Card"],
            Child = new StackPanel
            {
                Spacing = 4,
                Children =
                {
                    new TextBlock { Text = WireText.T(label), Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") },
                    valBlock,
                },
            },
        };
        Grid.SetColumn(card, col);
        return card;
    }

    private static StackPanel RankedSection(string heading, IEnumerable<Ranked> items, Action<Ranked> open)
    {
        var panel = new StackPanel { Spacing = 8 };
        panel.Children.Add(new TextBlock { Text = WireText.T(heading), Style = (Style)Application.Current.Resources["SectionTitle"] });
        foreach (var item in items)
        {
            var picked = item;
            var row = new Grid { ColumnSpacing = 12 };
            row.ColumnDefinitions.Add(new ColumnDefinition());
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var text = new StackPanel { Spacing = 2 };
            text.Children.Add(UiText.Skip(new TextBlock { Text = item.Name, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], TextTrimming = TextTrimming.CharacterEllipsis }));
            if (item.Detail.Length > 0)
                text.Children.Add(UiText.Skip(new TextBlock { Text = item.Detail, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"), TextTrimming = TextTrimming.CharacterEllipsis }));
            var count = new TextBlock { Text = Format.Count(item.Plays, "play"), Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"), VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(count, 1);
            row.Children.Add(text);
            row.Children.Add(count);
            var btn = new Button
            {
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
                Padding = new Thickness(12, 8, 12, 8),
                Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorDefaultBrush"),
                BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush"),
                Content = row,
            };
            btn.Click += (_, _) => open(picked);
            panel.Children.Add(btn);
        }
        return panel;
    }

    private static UIElement TrackList(TrackSet set, string summary, UIElement? top = null)
    {
        var header = new StackPanel { Spacing = 4 };
        if (top is not null) header.Children.Add(top);
        header.Children.Add(new TextBlock { Text = summary, Style = (Style)Application.Current.Resources["Secondary"], Margin = new Thickness(36, 8, 36, 8) });
        var list = new ListView
        {
            SelectionMode = ListViewSelectionMode.Extended,
            ShowsScrollingPlaceholders = false,
            ItemContainerStyle = (Style)Application.Current.Resources["TrackListItem"],
            ItemTemplate = (DataTemplate)Application.Current.Resources["TrackTemplate"],
            ItemsPanel = (ItemsPanelTemplate)Application.Current.Resources["TrackListPanel"],
            ItemsSource = set.Items,
            Header = header,
            Padding = new Thickness(0, 0, 0, 24),
        };
        TrackDrag.Enable(list);
        list.KeyDown += (_, args) =>
        {
            if (args.Key == VirtualKey.Enter && list.SelectedItem is TrackItem item)
            {
                item.Owner.Play(item);
                args.Handled = true;
            }
            else if (args.Key == VirtualKey.Escape && list.SelectedItems.Count > 0)
            {
                list.SelectedItems.Clear();
                args.Handled = true;
            }
        };
        return list;
    }
}
