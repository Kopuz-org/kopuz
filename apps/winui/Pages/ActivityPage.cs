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
    private uint? _recapDays = 30;
    private bool _choosing;
    private object? _applied;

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
        _refresh.Interval = TimeSpan.FromMilliseconds(500);
        _refresh.IsRepeating = false;
        _refresh.Tick += (_, _) => { if (_tab == "Tasks") Reload(); };
        Loaded += (_, _) => Session.Daemon.JobsChanged += OnJobsChanged;
        Unloaded += (_, _) => Session.Daemon.JobsChanged -= OnJobsChanged;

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
            if (Parameter is string requested && requested is "Tasks" or "Downloads" or "Listening" or "Recap") _tab = requested;
        }
        _choosing = true;
        _tabs.SelectedItem = _tabs.Items.First(item => (string)item.Tag == _tab);
        _choosing = false;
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
            _ => "Background job",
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

    private async Task<UIElement> RecapAsync(CancellationToken token)
    {
        var shownDays = _recapDays;
        var req = new ListeningStatsRequest();
        if (shownDays is { } days) req.Days = days;
        var stats = await Session.Daemon.Api.GetListeningStatsAsync(req, cancellationToken: token);
        token.ThrowIfCancellationRequested();

        var root = new StackPanel { Spacing = 20, Padding = new Thickness(36, 16, 36, 40) };
        var rangeRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        foreach (var (label, span) in new (string, uint?)[] { ("7 days", 7), ("30 days", 30), ("90 days", 90), ("All time", null) })
        {
            var active = shownDays == span;
            var btn = new Button
            {
                Content = label,
                Style = active ? (Style)Application.Current.Resources["AccentButtonStyle"] : (Style)Application.Current.Resources["DefaultButtonStyle"],
            };
            btn.Click += (_, _) =>
            {
                _recapDays = span;
                Reload();
            };
            rangeRow.Children.Add(btn);
        }
        root.Children.Add(rangeRow);

        if (stats.Plays == 0)
        {
            root.Children.Add(Message("", "No listening recap yet", "Play some music in this timeframe and your recap will appear here."));
            return new ScrollViewer { HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Content = root };
        }

        var hours = stats.Seconds / 3600.0;
        var timeText = hours >= 1 ? $"{hours:0.#} hrs" : $"{stats.Seconds / 60} min";
        var summary = new Grid { ColumnSpacing = 12 };
        for (var i = 0; i < 4; i++) summary.ColumnDefinitions.Add(new ColumnDefinition());
        summary.Children.Add(StatCard("Plays", stats.Plays.ToString("N0"), 0));
        summary.Children.Add(StatCard("Listening time", timeText, 1));
        summary.Children.Add(StatCard("Top artist", stats.Artists.FirstOrDefault()?.Name ?? "None", 2));
        summary.Children.Add(StatCard("Top album", stats.Albums.FirstOrDefault()?.Name ?? "None", 3));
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
            for (var i = 0; i < buckets.Count; i++)
            {
                chart.ColumnDefinitions.Add(new ColumnDefinition());
                var (start, end, plays) = buckets[i];
                var bar = new Microsoft.UI.Xaml.Shapes.Rectangle
                {
                    Height = Math.Max(4, 84.0 * plays / maxPlays),
                    RadiusX = 2,
                    RadiusY = 2,
                    VerticalAlignment = VerticalAlignment.Bottom,
                    Fill = global::Kopuz.Theme.Brush("AccentFillColorDefaultBrush"),
                };
                // The daemon buckets plays by UTC day number, not Unix seconds.
                var startLabel = DateTimeOffset.UnixEpoch.AddDays(start).ToString("MMM d");
                var date = start == end ? startLabel : $"{startLabel}–{DateTimeOffset.UnixEpoch.AddDays(end):MMM d}";
                ToolTipService.SetToolTip(bar, $"{date}: {Format.Count(plays, "play")}");
                Grid.SetColumn(bar, i);
                chart.Children.Add(bar);
            }
            var chartCard = new Border
            {
                Style = (Style)Application.Current.Resources["Card"],
                Child = new StackPanel
                {
                    Spacing = 8,
                    Children =
                    {
                        new TextBlock { Text = "Daily activity", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] },
                        chart,
                    },
                },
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
            panel.Children.Add(new TextBlock { Text = "Top songs", Style = (Style)Application.Current.Resources["SectionTitle"] });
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
            var artists = RankedSection("Top artists", stats.Artists.Take(10));
            Grid.SetColumn(artists, 0);
            cols.Children.Add(artists);
        }
        if (stats.Albums.Count > 0)
        {
            var albums = RankedSection("Top albums", stats.Albums.Take(10));
            Grid.SetColumn(albums, 1);
            cols.Children.Add(albums);
        }
        if (cols.Children.Count > 0) root.Children.Add(cols);

        return new ScrollViewer { HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Content = root };
    }

    private static Border StatCard(string label, string value, int col)
    {
        var card = new Border
        {
            Style = (Style)Application.Current.Resources["Card"],
            Child = new StackPanel
            {
                Spacing = 4,
                Children =
                {
                    new TextBlock { Text = label, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") },
                    new TextBlock { Text = value, Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"], TextTrimming = TextTrimming.CharacterEllipsis },
                },
            },
        };
        Grid.SetColumn(card, col);
        return card;
    }

    private static StackPanel RankedSection(string heading, IEnumerable<Ranked> items)
    {
        var panel = new StackPanel { Spacing = 8 };
        panel.Children.Add(new TextBlock { Text = heading, Style = (Style)Application.Current.Resources["SectionTitle"] });
        foreach (var item in items)
        {
            var row = new Grid { ColumnSpacing = 12 };
            row.ColumnDefinitions.Add(new ColumnDefinition());
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var text = new StackPanel { Spacing = 2 };
            text.Children.Add(new TextBlock { Text = item.Name, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], TextTrimming = TextTrimming.CharacterEllipsis });
            if (item.Detail.Length > 0)
                text.Children.Add(new TextBlock { Text = item.Detail, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"), TextTrimming = TextTrimming.CharacterEllipsis });
            var count = new TextBlock { Text = Format.Count(item.Plays, "play"), Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"), VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(count, 1);
            row.Children.Add(text);
            row.Children.Add(count);
            panel.Children.Add(new Border { Style = (Style)Application.Current.Resources["Card"], Padding = new Thickness(12, 8, 12, 8), Child = row });
        }
        return panel;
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
