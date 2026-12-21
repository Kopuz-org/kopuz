using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Kopuz.Pages;

/// <summary>Download a song or playlist from a link, or find one by name, in a chosen format; then its history.</summary>
public sealed partial class DownloaderPage : KopuzPage
{
    private readonly TextBox _url = new() { PlaceholderText = "Paste a link to a song, album or playlist", MinWidth = 320 };
    private readonly ComboBox _format = new() { MinWidth = 140 };
    private readonly Button _download = new() { Content = "Download" };
    private readonly InfoBar _refusal = new() { Severity = InfoBarSeverity.Error, IsOpen = false };
    private readonly InfoBar _active = new() { Severity = InfoBarSeverity.Informational, IsClosable = false, IsOpen = false, Title = "Downloading" };
    private readonly ProgressBar _progress = new() { Margin = new Thickness(0, 0, 0, 10) };
    private readonly StackPanel _history = new() { Spacing = 6 };
    private readonly Button _clear = new() { Content = "Clear history" };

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
        _active.Content = _progress;
        var search = new Button { Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { new FontIcon { Glyph = "", FontSize = 14 }, new TextBlock { Text = "Find…" } } } };
        search.Click += (_, _) => _ = SearchAsync();
        var options = new Button { Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { new FontIcon { Glyph = "", FontSize = 14 }, new TextBlock { Text = "Options…" } } } };
        options.Click += (_, _) => _ = OptionsAsync();
        _clear.Click += async (_, _) =>
        {
            if (!await Dialogs.ConfirmAsync("Clear download history?", "This removes all entries from your download history.", "Clear")) return;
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
            Text = "Save music from the web into your library folder.", Style = (Style)Application.Current.Resources["Secondary"],
        };
        var tools = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { search, options } };
        var historyHeader = new Grid { Margin = new Thickness(0, 20, 0, 4) };
        historyHeader.Children.Add(new TextBlock { Text = "History", Style = (Style)Application.Current.Resources["SectionTitle"] });
        _clear.HorizontalAlignment = HorizontalAlignment.Right;
        historyHeader.Children.Add(_clear);
        Content = Column(new StackPanel
        {
            Spacing = 10, Padding = new Thickness(36, 28, 36, 40),
            Children = { title, subtitle, input, tools, _refusal, _active, historyHeader, _history },
        }, 900);
        Loaded += (_, _) =>
        {
            Session.Daemon.JobProgressed += OnProgress;
            Session.Daemon.JobEnded += OnEnded;
        };
        Unloaded += (_, _) =>
        {
            Session.Daemon.JobProgressed -= OnProgress;
            Session.Daemon.JobEnded -= OnEnded;
        };
    }

    public override string? Section => "Downloader";

    protected override bool ReloadsOnLibrary => false;
    protected override bool ReloadsOnReconnect => true;

    protected override void ShowDisconnected()
    {
        _active.IsOpen = false;
        _history.Children.Clear();
        _history.Children.Add(Disconnected());
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        var formats = await Session.Daemon.Api.GetDownloadFormatsAsync(new GetDownloadFormatsRequest(), cancellationToken: token);
        // A format the daemon cannot make now (an encoder without ffmpeg) is left out rather than refused on download.
        var choices = formats.Formats.Where(option => option.Unavailable is null)
            .Select(option => new Choice<string>(WireText.Render(option.Label, option.Value), option.Value)).ToArray();
        var previous = (_format.SelectedItem as Choice<string>)?.Value;
        _format.ItemsSource = choices;
        _format.SelectedItem = choices.FirstOrDefault(choice => choice.Value == previous) ?? choices.FirstOrDefault();
        _format.Visibility = choices.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        var history = await Session.Daemon.Api.GetDownloaderHistoryAsync(new GetDownloaderHistoryRequest(), cancellationToken: token);
        token.ThrowIfCancellationRequested();
        _history.Children.Clear();
        _clear.Visibility = history.Entries.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        if (history.Entries.Count == 0)
            _history.Children.Add(Message("", "Nothing downloaded yet", "Paste a link above, or find a song by name."));
        foreach (var entry in history.Entries) _history.Children.Add(Row(entry));
        var jobs = await Session.Daemon.Api.GetJobsAsync(new GetJobsRequest(), cancellationToken: token);
        var running = jobs.Jobs.FirstOrDefault(job => job.Kind == JobKind.UrlDownload && job.State == JobState.Running);
        if (running is not null)
        {
            var progress = new JobProgress { Id = running.Id, Kind = running.Kind, Phase = running.Phase };
            if (running.HasCurrent) progress.Current = running.Current;
            if (running.HasTotal) progress.Total = running.Total;
            if (running.HasMessage) progress.Message = running.Message;
            OnProgress(progress);
        }
        else
        {
            _active.IsOpen = false;
        }
    }

    private static UIElement Row(DownloadHistoryEntry entry)
    {
        var failed = entry.State == DownloadState.Failed;
        var grid = new Grid { ColumnSpacing = 14 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.Children.Add(new FontIcon
        {
            Glyph = failed ? "" : "", FontSize = 18, VerticalAlignment = VerticalAlignment.Center,
            Foreground = global::Kopuz.Theme.Brush(failed ? "SystemFillColorCriticalBrush" : "SystemFillColorSuccessBrush"),
        });
        var text = new StackPanel { Spacing = 2 };
        text.Children.Add(new TextBlock { Text = entry.Title.Length > 0 ? entry.Title : entry.Url, TextTrimming = TextTrimming.CharacterEllipsis });
        text.Children.Add(new TextBlock
        {
            Text = Format.Join(entry.Format.ToUpperInvariant(), failed ? entry.Error ?? "Failed" : "Saved", entry.Title.Length > 0 ? entry.Url : null),
            Style = (Style)Application.Current.Resources["Secondary"], FontSize = 12,
        });
        Grid.SetColumn(text, 1);
        grid.Children.Add(text);
        return new Border { Style = (Style)Application.Current.Resources["Card"], Padding = new Thickness(16, 10, 16, 10), CornerRadius = new CornerRadius(4), Child = grid };
    }

    /// <summary>True when the daemon took the download.</summary>
    private async Task<bool> StartAsync(string url)
    {
        if (url.Length == 0) return false;
        _refusal.IsOpen = false;
        _download.IsEnabled = false;
        try
        {
            _active.IsOpen = true;
            _active.Message = "Starting…";
            _progress.IsIndeterminate = true;
            await Session.Daemon.Api.DownloadUrlAsync(new DownloadUrlRequest { Url = url, Format = (_format.SelectedItem as Choice<string>)?.Value ?? "" },
                cancellationToken: Session.Lifetime);
            _url.Text = "";
            return true;
        }
        catch (RpcException error)
        {
            Reload();
            _refusal.Title = "Couldn't download that";
            _refusal.Message = error.Status.Detail;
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
        _active.IsOpen = true;
        var percent = progress.HasTotal && progress.Total > 0 && progress.HasCurrent ? (int)(progress.Current * 100 / progress.Total) : (int?)null;
        _active.Message = Format.Join(progress.HasMessage ? progress.Message : null,
            progress.Phase == "processing" ? "Processing" : percent is { } value ? $"{value}%" : progress.Phase);
        _progress.IsIndeterminate = percent is null;
        if (percent is { } done) _progress.Value = done;
    }

    private void OnEnded(JobFinished finished)
    {
        if (finished.Kind != JobKind.UrlDownload) return;
        _active.IsOpen = false;
        Reload();
    }

    private async Task SearchAsync()
    {
        var query = new AutoSuggestBox { PlaceholderText = "Song, artist or album", QueryIcon = new SymbolIcon(Symbol.Find), MinWidth = 420 };
        var results = new StackPanel { Spacing = 6, MinHeight = 120 };
        var status = new TextBlock { Style = (Style)Application.Current.Resources["Secondary"] };
        var body = new StackPanel { Spacing = 12, Children = { query, status, new ScrollViewer { Content = results, MaxHeight = 380 } } };
        var dialog = Dialogs.Create("Find music to download", body, "", "Close");
        CancellationTokenSource? searching = null;
        query.QuerySubmitted += async (_, args) =>
        {
            var text = args.QueryText.Trim();
            if (text.Length == 0) return;
            // A newer query owns the results; the older one is cancelled and its answer dropped.
            searching?.Cancel();
            using var mine = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
            searching = mine;
            status.Text = WireText.T("Searching…");
            results.Children.Clear();
            try
            {
                var found = await Session.Daemon.Api.SearchDownloadsAsync(new SearchDownloadsRequest { Query = text }, cancellationToken: mine.Token);
                if (mine.IsCancellationRequested) return;
                status.Text = found.Candidates.Count == 0 ? "Nothing found." : "";
                foreach (var candidate in found.Candidates)
                {
                    var grid = new Grid { ColumnSpacing = 12 };
                    grid.ColumnDefinitions.Add(new ColumnDefinition());
                    grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                    grid.Children.Add(new StackPanel
                    {
                        Children =
                        {
                            new TextBlock { Text = candidate.Title, TextTrimming = TextTrimming.CharacterEllipsis },
                            new TextBlock { Text = Format.Join(candidate.Artist, candidate.Album, candidate.DurationSecs > 0 ? Format.Duration(candidate.DurationSecs * 1000) : null),
                                Style = (Style)Application.Current.Resources["Secondary"], FontSize = 12 },
                        },
                    });
                    var get = new Button { Content = new FontIcon { Glyph = "", FontSize = 14 } };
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
                if (!mine.IsCancellationRequested) status.Text = error.Status.Detail;
            }
            finally
            {
                if (ReferenceEquals(searching, mine)) searching = null;
            }
        };
        await dialog.ShowAsync();
    }

    private async Task OptionsAsync()
    {
        try
        {
            var settings = await Session.Daemon.Api.GetDownloaderSettingsAsync(new GetDownloaderSettingsRequest(), cancellationToken: Session.Lifetime);
            var form = new SchemaForm(settings.Fields);
            await Dialogs.EditAsync("Downloader options", form.Body, async token =>
            {
                var request = new SetDownloaderSettingsRequest();
                request.Values.AddRange(form.Answers(secret: false, changesOnly: true));
                if (request.Values.Count > 0) await Session.Daemon.Api.SetDownloaderSettingsAsync(request, cancellationToken: token);
                return null;
            });
        }
        catch (RpcException error)
        {
            Session.Error(error);
        }
    }
}
