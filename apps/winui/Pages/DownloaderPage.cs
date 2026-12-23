using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Pages;

/// <summary>Download a song or playlist from a link, or find one by name, in a chosen format; active queue and history.</summary>
public sealed partial class DownloaderPage : KopuzPage
{
    private readonly TextBox _url = new() { PlaceholderText = WireText.T("Paste a link to a song, album or playlist"), MinWidth = 320 };
    private readonly ComboBox _format = new() { MinWidth = 140 };
    private readonly Button _download = new() { Content = WireText.T("Download") };
    private readonly TextBlock _outputFolder = UiText.Skip(new TextBlock { Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"), VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis });
    private readonly Button _openOutput = new() { Content = WireText.T("Open folder"), Visibility = Visibility.Collapsed };
    private readonly TextBlock _unavailableFormats = new() { Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"), TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed };
    private readonly InfoBar _refusal = new() { Severity = InfoBarSeverity.Error, IsOpen = false };
    private readonly InfoBar _active = new() { Severity = InfoBarSeverity.Informational, IsClosable = false, IsOpen = false, Title = WireText.T("Downloading") };
    private readonly ProgressBar _progress = new() { Margin = new Thickness(0, 0, 0, 10) };
    private readonly Button _stopActive = new() { Content = WireText.T("Stop") };
    private readonly StackPanel _offlineQueue = new() { Spacing = 6, Visibility = Visibility.Collapsed };
    private readonly StackPanel _history = new() { Spacing = 6 };
    private readonly Button _clear = new() { Content = WireText.T("Clear history") };
    private string? _activeJobId;
    private bool _subscribed;

    public DownloaderPage()
    {
        _download.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_url, WireText.T("Media URL"));
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_format, WireText.T("Download format"));
        _download.Click += (_, _) => _ = StartAsync(_url.Text.Trim());
        _url.KeyDown += (_, args) =>
        {
            if (args.Key != Windows.System.VirtualKey.Enter) return;
            _ = StartAsync(_url.Text.Trim());
            args.Handled = true;
        };
        _stopActive.Click += async (_, _) =>
        {
            if (_activeJobId is not { } id) return;
            _stopActive.IsEnabled = false;
            if (!await Session.Try(token => Session.Daemon.Api.CancelJobAsync(new JobId { Id = id }, cancellationToken: token).ResponseAsync))
                _stopActive.IsEnabled = true;
        };
        _active.Content = _progress;
        _active.ActionButton = _stopActive;

        _openOutput.Click += async (_, _) =>
        {
            var dir = Session.Config?.DownloaderOutputDir;
            if (string.IsNullOrWhiteSpace(dir)) return;
            try
            {
                Directory.CreateDirectory(dir);
                await Windows.System.Launcher.LaunchFolderPathAsync(dir);
            }
            catch (Exception error)
            {
                Session.Notify(error.Message, InfoBarSeverity.Warning);
            }
        };

        var search = new Button { Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { new FontIcon { Glyph = "\uE721", FontSize = 14 }, new TextBlock { Text = WireText.T("Find…") } } } };
        search.Click += (_, _) => _ = SearchAsync();
        var options = new Button { Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { new FontIcon { Glyph = "\uE713", FontSize = 14 }, new TextBlock { Text = WireText.T("Options…") } } } };
        options.Click += (_, _) => _ = OptionsAsync();
        _clear.Click += async (_, _) =>
        {
            if (!await Dialogs.ConfirmDestructiveAsync("Clear download history?", "This removes all entries from your download history.", "Clear")) return;
            if (await Session.Try(token => Session.Daemon.Api.ClearDownloaderHistoryAsync(new ClearDownloaderHistoryRequest(), cancellationToken: token).ResponseAsync))
                Reload();
        };

        var input = new Grid { ColumnSpacing = 8 };
        input.ColumnDefinitions.Add(new ColumnDefinition());
        input.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        input.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(_format, 1);
        Grid.SetColumn(_download, 2);
        input.Children.Add(_url);
        input.Children.Add(_format);
        input.Children.Add(_download);
        var title = new TextBlock { Text = WireText.T("Downloads"), Style = (Style)Application.Current.Resources["PageTitle"] };
        var subtitle = new TextBlock
        {
            Text = WireText.T("Save music from the web into your library folder."), Style = (Style)Application.Current.Resources["Secondary"],
        };
        var tools = new Grid { ColumnSpacing = 12 };
        tools.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        tools.ColumnDefinitions.Add(new ColumnDefinition());
        tools.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        tools.Children.Add(new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { search, options } });
        Grid.SetColumn(_outputFolder, 1);
        Grid.SetColumn(_openOutput, 2);
        tools.Children.Add(_outputFolder);
        tools.Children.Add(_openOutput);

        var historyHeader = new Grid { Margin = new Thickness(0, 20, 0, 4) };
        historyHeader.Children.Add(new TextBlock { Text = WireText.T("History"), Style = (Style)Application.Current.Resources["SectionTitle"] });
        _clear.HorizontalAlignment = HorizontalAlignment.Right;
        historyHeader.Children.Add(_clear);
        Content = Column(new StackPanel
        {
            Spacing = 10, Padding = new Thickness(36, 28, 36, 40),
            Children = { title, subtitle, input, tools, _unavailableFormats, _refusal, _active, _offlineQueue, historyHeader, _history },
        }, 900);
        Loaded += (_, _) =>
        {
            if (_subscribed) return;
            _subscribed = true;
            Session.Daemon.JobProgressed += OnProgress;
            Session.Daemon.JobEnded += OnEnded;
        };
        Unloaded += (_, _) =>
        {
            if (!_subscribed) return;
            _subscribed = false;
            Session.Daemon.JobProgressed -= OnProgress;
            Session.Daemon.JobEnded -= OnEnded;
        };
    }

    public override string? Section => "Downloader";

    protected override bool ReloadsOnLibrary => false;
    protected override bool ReloadsOnReconnect => true;

    protected override void ShowDisconnected()
    {
        _progress.IsIndeterminate = false;
        _active.IsOpen = false;
        _activeJobId = null;
        _offlineQueue.Visibility = Visibility.Collapsed;
        _history.Children.Clear();
        _history.Children.Add(Disconnected());
    }

    protected override void ShowError(RpcException error)
    {
        _active.IsOpen = false;
        _history.Children.Clear();
        _history.Children.Add(Message("\uE783", "Couldn't load downloads", Session.DescribeError(error), ("Try again", Reload, true)));
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        var outDir = Session.Config?.DownloaderOutputDir ?? "";
        _outputFolder.Text = outDir.Length > 0 ? outDir : "";
        _openOutput.Visibility = outDir.Length > 0 ? Visibility.Visible : Visibility.Collapsed;

        var formats = await Session.Daemon.Api.GetDownloadFormatsAsync(new GetDownloadFormatsRequest(), cancellationToken: token);
        var choices = formats.Formats.Where(option => option.Unavailable is null)
            .Select(option => new Choice<string>(WireText.Render(option.Label, option.Value), option.Value)).ToArray();
        var missing = formats.Formats.Where(option => option.Unavailable is not null)
            .Select(option => $"{WireText.Render(option.Label, option.Value)} ({WireText.Render(option.Unavailable)})").ToList();
        _unavailableFormats.Text = missing.Count > 0 ? $"{WireText.T("Unavailable formats")}: {string.Join(" · ", missing)}" : "";
        _unavailableFormats.Visibility = missing.Count > 0 ? Visibility.Visible : Visibility.Collapsed;

        var previous = (_format.SelectedItem as Choice<string>)?.Value;
        _format.ItemsSource = choices;
        _format.SelectedItem = choices.FirstOrDefault(choice => choice.Value == previous) ?? choices.FirstOrDefault();
        _format.Visibility = choices.Length > 0 ? Visibility.Visible : Visibility.Collapsed;

        await LoadOfflineQueueAsync(token);

        var history = await Session.Daemon.Api.GetDownloaderHistoryAsync(new GetDownloaderHistoryRequest(), cancellationToken: token);
        token.ThrowIfCancellationRequested();
        _history.Children.Clear();
        _clear.Visibility = history.Entries.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        if (history.Entries.Count == 0)
            _history.Children.Add(Message("\uE896", "Nothing downloaded yet", "Paste a link above, or find a song by name."));
        foreach (var entry in history.Entries) _history.Children.Add(Row(entry));
        var jobs = await Session.Daemon.Api.GetJobsAsync(new GetJobsRequest(), cancellationToken: token);
        var running = jobs.Jobs.FirstOrDefault(job => job.Kind == JobKind.UrlDownload && job.State == JobState.Running);
        if (running is not null)
        {
            _activeJobId = running.Id;
            _stopActive.IsEnabled = true;
            var progress = new JobProgress { Id = running.Id, Kind = running.Kind, Phase = running.Phase };
            if (running.HasCurrent) progress.Current = running.Current;
            if (running.HasTotal) progress.Total = running.Total;
            if (running.HasMessage) progress.Message = running.Message;
            OnProgress(progress);
        }
        else
        {
            _activeJobId = null;
            _progress.IsIndeterminate = false;
            _active.IsOpen = false;
        }
    }

    private async Task LoadOfflineQueueAsync(CancellationToken token)
    {
        _offlineQueue.Children.Clear();
        try
        {
            var statuses = await Session.Daemon.Api.GetDownloadStatusesAsync(new GetDownloadStatusesRequest(), cancellationToken: token);
            token.ThrowIfCancellationRequested();
            if (statuses.Items.Count == 0)
            {
                _offlineQueue.Visibility = Visibility.Collapsed;
                return;
            }
            _offlineQueue.Children.Add(new TextBlock
            {
                Text = $"{WireText.T("Offline download queue")} ({statuses.Items.Count})",
                Style = (Style)Application.Current.Resources["SectionTitle"],
                Margin = new Thickness(0, 12, 0, 4),
            });
            foreach (var item in statuses.Items.Take(20))
            {
                var state = item.State switch
                {
                    DownloadItemState.DownloadItemDownloading => WireText.T("Downloading…"),
                    DownloadItemState.DownloadItemFailed => WireText.T("Failed"),
                    _ => WireText.T("Queued"),
                };
                _offlineQueue.Children.Add(new Border
                {
                    Style = (Style)Application.Current.Resources["Card"],
                    Padding = new Thickness(14, 8, 14, 8),
                    Child = UiText.Skip(new TextBlock { Text = $"{item.Key} · {state}", TextTrimming = TextTrimming.CharacterEllipsis }),
                });
            }
            _offlineQueue.Visibility = Visibility.Visible;
        }
        catch (RpcException)
        {
            _offlineQueue.Visibility = Visibility.Collapsed;
        }
    }

    private UIElement Row(DownloadHistoryEntry entry)
    {
        var failed = entry.State == DownloadState.Failed;
        var grid = new Grid { ColumnSpacing = 12 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.Children.Add(new FontIcon
        {
            Glyph = failed ? "\uE783" : "\uE73E", FontSize = 18, VerticalAlignment = VerticalAlignment.Center,
            Foreground = global::Kopuz.Theme.Brush(failed ? "SystemFillColorCriticalBrush" : "SystemFillColorSuccessBrush"),
        });
        var errorDetail = entry.HasError && entry.Error.Length > 0 ? entry.Error : WireText.T("Failed");
        var text = new StackPanel { Spacing = 2 };
        text.Children.Add(UiText.Skip(new TextBlock { Text = entry.Title.Length > 0 ? entry.Title : entry.Url, TextTrimming = TextTrimming.CharacterEllipsis }));
        text.Children.Add(UiText.Skip(new TextBlock
        {
            Text = Format.Join(entry.Format.ToUpperInvariant(), failed ? errorDetail : WireText.T("Saved"), entry.Title.Length > 0 ? entry.Url : null),
            Style = (Style)Application.Current.Resources["Secondary"], FontSize = 12,
        }));
        Grid.SetColumn(text, 1);
        grid.Children.Add(text);

        var rowActions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, VerticalAlignment = VerticalAlignment.Center };
        if (failed && entry.Url.Length > 0)
        {
            var retry = new Button { Style = (Style)Application.Current.Resources["SubtleButton"], Padding = new Thickness(6), Content = new FontIcon { Glyph = "\uE72C", FontSize = 14 } };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(retry, WireText.T("Retry"));
            ToolTipService.SetToolTip(retry, WireText.T("Retry"));
            retry.Click += (_, _) => _ = StartAsync(entry.Url, entry.Format);
            rowActions.Children.Add(retry);
        }
        if (entry.Url.Length > 0)
        {
            var copy = new Button { Style = (Style)Application.Current.Resources["SubtleButton"], Padding = new Thickness(6), Content = new FontIcon { Glyph = "\uE8C8", FontSize = 14 } };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(copy, WireText.T("Copy link"));
            ToolTipService.SetToolTip(copy, WireText.T("Copy link"));
            copy.Click += (_, _) =>
            {
                if (Actions.TryCopyText(entry.Url)) Session.Notify("Link copied", InfoBarSeverity.Success);
            };
            rowActions.Children.Add(copy);
        }
        Grid.SetColumn(rowActions, 2);
        grid.Children.Add(rowActions);
        return new Border { Style = (Style)Application.Current.Resources["Card"], Padding = new Thickness(16, 10, 12, 10), CornerRadius = new CornerRadius(4), Child = grid };
    }

    /// <summary>True when the daemon took the download.</summary>
    private async Task<bool> StartAsync(string url, string? format = null)
    {
        if (url.Length == 0) return false;
        _refusal.IsOpen = false;
        _download.IsEnabled = false;
        try
        {
            _active.IsOpen = true;
            _active.Message = WireText.T("Starting…");
            _progress.IsIndeterminate = true;
            _stopActive.IsEnabled = true;
            var chosenFormat = !string.IsNullOrEmpty(format) ? format : (_format.SelectedItem as Choice<string>)?.Value ?? "";
            await Session.Daemon.Api.DownloadUrlAsync(new DownloadUrlRequest { Url = url, Format = chosenFormat },
                cancellationToken: Session.Lifetime);
            _url.Text = "";
            return true;
        }
        catch (RpcException error)
        {
            Reload();
            _refusal.Title = WireText.T("Couldn't download that");
            _refusal.Message = Session.DescribeError(error);
            _refusal.IsOpen = true;
            return false;
        }
        finally
        {
            _download.IsEnabled = true;
        }
    }

    private void OnProgress(JobProgress progress)
    {
        if (progress.Kind != JobKind.UrlDownload) return;
        _activeJobId = progress.Id;
        _stopActive.IsEnabled = true;
        _active.IsOpen = true;
        var percent = progress.HasTotal && progress.Total > 0 && progress.HasCurrent ? (int)(progress.Current * 100 / progress.Total) : (int?)null;
        _active.Message = Format.Join(progress.HasMessage ? progress.Message : null,
            progress.Phase == "processing" ? WireText.T("Processing") : percent is { } value ? $"{value}%" : progress.Phase);
        _progress.IsIndeterminate = percent is null;
        if (percent is { } done) _progress.Value = done;
    }

    private void OnEnded(JobFinished finished)
    {
        if (finished.Kind is not (JobKind.UrlDownload or JobKind.Download)) return;
        if (finished.Kind == JobKind.UrlDownload)
        {
            _activeJobId = null;
            _progress.IsIndeterminate = false;
            _active.IsOpen = false;
        }
        Reload();
    }

    private async Task SearchAsync()
    {
        var query = new AutoSuggestBox { PlaceholderText = WireText.T("Song, artist or album"), QueryIcon = new SymbolIcon(Symbol.Find), MinWidth = 440 };
        var results = new StackPanel { Spacing = 6, MinHeight = 120 };
        var ring = new ProgressRing { Width = 18, Height = 18, IsActive = false, Visibility = Visibility.Collapsed };
        var status = new TextBlock { Style = (Style)Application.Current.Resources["Secondary"], TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center };
        var statusRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { ring, status } };
        var body = new StackPanel { Spacing = 12, Children = { query, statusRow, new ScrollViewer { Content = results, MaxHeight = 380 } } };
        var dialog = Dialogs.Create("Find music to download", body, "", "Close");
        CancellationTokenSource? searching = null;
        dialog.Closed += (_, _) => searching?.Cancel();
        query.QuerySubmitted += async (_, args) =>
        {
            var text = args.QueryText.Trim();
            if (text.Length == 0) return;
            searching?.Cancel();
            using var mine = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
            searching = mine;
            ring.IsActive = true;
            ring.Visibility = Visibility.Visible;
            status.Text = WireText.T("Searching…");
            results.Children.Clear();
            try
            {
                var found = await Session.Daemon.Api.SearchDownloadsAsync(new SearchDownloadsRequest { Query = text }, cancellationToken: mine.Token);
                if (mine.IsCancellationRequested) return;
                status.Text = found.Candidates.Count == 0 ? WireText.T("Nothing found.") : "";
                foreach (var candidate in found.Candidates)
                {
                    var grid = new Grid { ColumnSpacing = 12 };
                    grid.ColumnDefinitions.Add(new ColumnDefinition());
                    grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                    grid.Children.Add(new StackPanel
                    {
                        Children =
                        {
                            UiText.Skip(new TextBlock { Text = candidate.Title, TextTrimming = TextTrimming.CharacterEllipsis }),
                            UiText.Skip(new TextBlock
                            {
                                Text = Format.Join(candidate.Artist, candidate.Album, candidate.DurationSecs > 0 ? Format.Duration(candidate.DurationSecs * 1000) : null),
                                Style = (Style)Application.Current.Resources["Secondary"], FontSize = 12,
                            }),
                        },
                    });
                    var get = new Button { Content = new FontIcon { Glyph = "\uE896", FontSize = 14 } };
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(get, $"Download {candidate.Title}");
                    ToolTipService.SetToolTip(get, WireText.T("Download"));
                    get.Click += async (_, _) =>
                    {
                        get.IsEnabled = false;
                        if (!await StartAsync(candidate.Url)) get.IsEnabled = true;
                    };
                    Grid.SetColumn(get, 1);
                    grid.Children.Add(get);
                    results.Children.Add(grid);
                }
            }
            catch (RpcException error)
            {
                if (!mine.IsCancellationRequested) status.Text = Session.DescribeError(error);
            }
            catch (OperationCanceledException)
            {
            }
            finally
            {
                if (ReferenceEquals(searching, mine))
                {
                    searching = null;
                    ring.IsActive = false;
                    ring.Visibility = Visibility.Collapsed;
                }
            }
        };
        await Dialogs.ShowAsync(dialog);
    }

    private async Task OptionsAsync()
    {
        try
        {
            var settings = await Session.Daemon.Api.GetDownloaderSettingsAsync(new GetDownloaderSettingsRequest(), cancellationToken: Session.Lifetime);
            var form = new SchemaForm(settings.Fields, Session.ConfigView?.Locks);
            if (await Dialogs.EditAsync("Downloader options", form.Body, async token =>
            {
                var request = new SetDownloaderSettingsRequest();
                request.Values.AddRange(form.Answers(secret: false, changesOnly: true));
                if (request.Values.Count > 0) await Session.Daemon.Api.SetDownloaderSettingsAsync(request, cancellationToken: token);
                return null;
            }))
            {
                await Session.RefreshConfigAsync();
                Reload();
            }
        }
        catch (RpcException error)
        {
            Session.Error(error);
        }
    }
}
