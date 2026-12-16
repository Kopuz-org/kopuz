using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Controls;

/// <summary>The playing song's lyrics: synced lines that follow the playhead and seek on click, else plain text.</summary>
public sealed partial class LyricsView : UserControl
{
    private readonly DispatcherQueueTimer _clock;
    private List<LyricItem> _lines = [];
    private CancellationTokenSource? _load;
    private string? _key;
    private int _current = -1;

    public LyricsView()
    {
        InitializeComponent();
        _clock = DispatcherQueue.CreateTimer();
        _clock.Interval = TimeSpan.FromMilliseconds(100);
        _clock.Tick += (_, _) => Follow();
        Loaded += (_, _) =>
        {
            Session.Daemon.TrackChanged += OnTrackChanged;
            Session.Daemon.PropertyChanged += OnDaemonChanged;
            _clock.Start();
            OnTrackChanged();
        };
        Unloaded += (_, _) =>
        {
            Session.Daemon.TrackChanged -= OnTrackChanged;
            Session.Daemon.PropertyChanged -= OnDaemonChanged;
            _clock.Stop();
            _load?.Cancel();
            _key = null;
        };
    }

    public double LineSize { get; set; } = 18;

    /// <summary>Only an active view follows the playing song, so hidden ones fetch nothing.</summary>
    public bool Active
    {
        get => _active;
        set
        {
            if (_active == value) return;
            _active = value;
            if (!value) _key = null;
            if (value && IsLoaded) OnTrackChanged();
        }
    }

    private bool _active;

    // On reconnect the track can arrive before Connected does, and the same track raises no TrackChanged again.
    private void OnDaemonChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs args)
    {
        if (args.PropertyName == nameof(Daemon.Connected)) OnTrackChanged();
    }

    private void OnTrackChanged()
    {
        if (!_active) return;
        var key = Session.Daemon.Connected ? Session.Daemon.Track?.Key : null;
        if (key == _key) return;
        _key = key;
        _ = LoadAsync(key);
    }

    private void Show(string? message)
    {
        Empty.Visibility = message is null ? Visibility.Collapsed : Visibility.Visible;
        EmptyText.Text = message ?? "";
        if (message is not null)
        {
            Synced.Visibility = PlainScroller.Visibility = Visibility.Collapsed;
        }
    }

    private async Task LoadAsync(string? key)
    {
        _load?.Cancel();
        _lines = [];
        _current = -1;
        Synced.ItemsSource = null;
        if (key is null)
        {
            Show(Session.Daemon.Connected ? "Play a song to see its lyrics." : "Connect to Kopuz to see lyrics.");
            return;
        }
        Show("Looking for lyrics…");
        using var request = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
        _load = request;
        try
        {
            var lyrics = await Session.Daemon.Api.GetLyricsAsync(new TrackRef { Key = key }, cancellationToken: request.Token);
            if (request.IsCancellationRequested) return;
            _lines = BuildLines(lyrics.Synced);
            if (_lines.Count > 0)
            {
                Show(null);
                Synced.ItemsSource = _lines;
                Synced.Visibility = Visibility.Visible;
                Follow();
            }
            else if (!string.IsNullOrWhiteSpace(lyrics.Plain))
            {
                Show(null);
                Plain.Text = lyrics.Plain;
                Plain.FontSize = LineSize - 2;
                PlainScroller.Visibility = Visibility.Visible;
                PlainScroller.ChangeView(null, 0, null, true);
            }
            else
            {
                Show("No lyrics for this song.");
            }
        }
        catch (RpcException error) when (!request.IsCancellationRequested)
        {
            Show(error.StatusCode == StatusCode.NotFound ? "No lyrics for this song." : error.Status.Detail);
        }
        catch (RpcException)
        {
        }
        finally
        {
            if (ReferenceEquals(_load, request)) _load = null;
        }
    }

    /// <summary>Synced lines in order, with a note filling over any instrumental break of five seconds or more, the intro included.</summary>
    private List<LyricItem> BuildLines(IEnumerable<LyricLine> synced)
    {
        var romanize = Session.Config?.RomanizeLyrics == true;
        var lines = synced.OrderBy(line => line.StartMs).ToList();
        var items = new List<LyricItem>();
        var main = lines.Where(line => !line.Background).ToList();
        if (main.Count > 0 && main[0].StartMs >= 5000)
            items.Add(new LyricItem(new LyricLine { StartMs = 0, Text = "" }, LineSize, false, main[0].StartMs));
        for (var at = 0; at < lines.Count; at++)
        {
            var line = lines[at];
            items.Add(new LyricItem(line, LineSize, romanize));
            if (line.Background || !line.HasEndMs) continue;
            var next = lines.Skip(at + 1).FirstOrDefault(other => !other.Background);
            if (next is not null && next.StartMs >= line.EndMs + 5000)
                items.Add(new LyricItem(new LyricLine { StartMs = line.EndMs, Text = "" }, LineSize, false, next.StartMs));
        }
        // Gaps land after background lines that start inside them; Follow needs the items in time order.
        return items.OrderBy(item => item.Line.StartMs).ToList();
    }

    private void Follow()
    {
        if (_lines.Count == 0) return;
        var position = (long)Session.Daemon.PositionMs - Offset();
        var index = _lines.FindLastIndex(item => (long)item.Line.StartMs <= position);
        if (index >= 0) _lines[index].Position = position;
        if (index == _current) return;
        _current = index;
        for (var at = 0; at < _lines.Count; at++)
        {
            _lines[at].Current = at == index;
            _lines[at].Past = at < index;
        }
        if (index < 0) return;
        _scroller ??= FindScroller(Synced);
        if (Synced.ContainerFromIndex(index) is UIElement container && _scroller?.Content is UIElement content)
        {
            var top = container.TransformToVisual(content).TransformPoint(new Windows.Foundation.Point(0, 0)).Y;
            _scroller.ChangeView(null, Math.Max(0, top - _scroller.ViewportHeight / 3), null, false);
        }
        else
        {
            Synced.ScrollIntoView(_lines[index], ScrollIntoViewAlignment.Leading);
        }
    }

    private ScrollViewer? _scroller;

    private static ScrollViewer? FindScroller(DependencyObject root)
    {
        for (var index = 0; index < Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChildrenCount(root); index++)
        {
            var child = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChild(root, index);
            if (child is ScrollViewer found) return found;
            if (FindScroller(child) is { } deeper) return deeper;
        }
        return null;
    }

    /// <summary>How far behind the playhead the heard audio is: the measured output latency, or the user's own offset.</summary>
    private static long Offset()
    {
        var config = Session.Config;
        if (config?.LyricsOffsetAuto == true) return Session.Daemon.State is { HasOutputLatencyMs: true } state ? (long)state.OutputLatencyMs : 0;
        return config?.LyricsOffsetMs ?? 0;
    }

    private void OnLineClick(object sender, ItemClickEventArgs args)
    {
        if (args.ClickedItem is LyricItem item && Session.Daemon.Track?.Seekable == true) Session.Daemon.Seek(item.Line.StartMs);
    }
}
