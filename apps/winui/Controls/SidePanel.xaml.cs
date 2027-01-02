using System.ComponentModel;
using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Page = Kopuz.V1.Page;

namespace Kopuz.Controls;

/// <summary>The pane beside the page: a windowed view of the queue in play order, reorderable by drag, or the lyrics.</summary>
public sealed partial class SidePanel : UserControl
{
    private const uint QueueWindowSize = 200;
    private const uint QueueHistoryContext = 25;
    private const uint QueueSavePageSize = 500;

    private CancellationTokenSource? _load;
    private TrackSet _queue = new(TrackColumns.Queue);
    private ulong _revision;
    private uint _totalCount;
    private uint _windowOffset;
    private uint? _currentPosition;
    private bool _choosing;
    private bool _active;
    private bool _moving;
    private bool _isDragging;
    private bool _pendingRefresh;
    private bool _hasSnapshot;
    private bool _headerVisible = true;
    private bool _subscribed;

    public SidePanel()
    {
        InitializeComponent();
        Loaded += (_, _) =>
        {
            if (!_subscribed)
            {
                _subscribed = true;
                Session.Daemon.QueueChanged += OnQueueChanged;
                Session.Daemon.TrackChanged += OnTrackChanged;
                Session.Daemon.StateChanged += OnDaemonStateChanged;
                Session.Daemon.PropertyChanged += OnDaemonPropertyChanged;
                Session.SourceChanged += UpdateSaveEnabled;
                Session.FavoritesChanged += OnFavoritesChanged;
            }
            if (_active && Pane == SidePane.Queue) _ = RefreshQueueAsync();
        };
        Unloaded += (_, _) =>
        {
            _load?.Cancel();
            if (!_subscribed) return;
            _subscribed = false;
            Session.Daemon.QueueChanged -= OnQueueChanged;
            Session.Daemon.TrackChanged -= OnTrackChanged;
            Session.Daemon.StateChanged -= OnDaemonStateChanged;
            Session.Daemon.PropertyChanged -= OnDaemonPropertyChanged;
            Session.SourceChanged -= UpdateSaveEnabled;
            Session.FavoritesChanged -= OnFavoritesChanged;
        };
    }

    private void OnQueueChanged() => _ = RefreshQueueAsync();
    private void OnTrackChanged() => _ = RefreshQueueAsync();

    private void OnDaemonPropertyChanged(object? sender, PropertyChangedEventArgs args)
    {
        if (args.PropertyName == nameof(Daemon.Connected)) _ = RefreshQueueAsync(force: true);
    }

    private void OnFavoritesChanged()
    {
        foreach (var item in _queue.Items) item.RefreshFavorite();
    }

    private void OnDaemonStateChanged()
    {
        if (!_active || Pane != SidePane.Queue || _moving || !_hasSnapshot) return;
        var queue = Session.Daemon.State?.Queue;
        if (queue is null) return;
        uint? position = queue.HasIndex ? queue.Index : null;
        if (queue.Rev != _revision || position != _currentPosition)
        {
            if (_isDragging) { _pendingRefresh = true; return; }
            _ = RefreshQueueAsync();
        }
    }

    private void UpdateSaveEnabled() =>
        SaveQueueItem.IsEnabled = _hasSnapshot && Session.CanEditPlaylists && _totalCount > 0;

    private void ClearQueueState()
    {
        _hasSnapshot = false;
        _revision = 0;
        _totalCount = 0;
        _windowOffset = 0;
        _currentPosition = null;
        _queue = new TrackSet(TrackColumns.Queue);
        _current = null;
        QueueList.ItemsSource = null;
        Summary.Visibility = Visibility.Collapsed;
        JumpButton.Visibility = Visibility.Collapsed;
        LoadEarlierButton.Visibility = LoadMoreButton.Visibility = Visibility.Collapsed;
        SaveQueueItem.IsEnabled = false;
    }

    private static uint WindowOffset(uint? position, uint? total = null)
    {
        if (position is not { } pos) return 0;
        if (total is <= QueueWindowSize) return 0;
        var start = pos > QueueHistoryContext ? pos - QueueHistoryContext : 0;
        if (total is { } count && count > QueueWindowSize)
            start = Math.Min(start, count - QueueWindowSize);
        return start;
    }

    private bool CoversPosition(uint? position)
    {
        if (position is not { } pos) return _windowOffset == 0;
        var end = _windowOffset + (uint)_queue.Items.Count;
        return pos >= _windowOffset && pos < end;
    }

    private void ApplyCurrentPosition(uint? position, bool scroll)
    {
        _currentPosition = position;
        TrackItem? current = null;
        foreach (var item in _queue.Items)
        {
            var playing = position is { } pos && item.QueuePosition == pos;
            item.Playing = playing;
            if (playing) current = item;
        }
        UpdateSummary(current);
        if (scroll && current is not null) QueueList.ScrollIntoView(current, ScrollIntoViewAlignment.Leading);
    }

    public SidePane Pane { get; private set; } = SidePane.Queue;

    public bool HeaderVisible
    {
        get => _headerVisible;
        set
        {
            _headerVisible = value;
            UpdateHeaderVisibility();
        }
    }

    private void UpdateHeaderVisibility()
    {
        var showQueueMenu = Pane == SidePane.Queue;
        Tabs.Visibility = CloseButton.Visibility = _headerVisible ? Visibility.Visible : Visibility.Collapsed;
        QueueMenu.Visibility = showQueueMenu ? Visibility.Visible : Visibility.Collapsed;
        Header.Visibility = _headerVisible || showQueueMenu ? Visibility.Visible : Visibility.Collapsed;
    }

    public void RefreshLanguage()
    {
        UpdateSummary(_current);
        UpdateWindowButtons();
        if (!Session.Daemon.Connected)
            QueueEmptyText.Text = WireText.T("Connect to Kopuz to see what's playing next.");
        else if (_totalCount == 0)
            QueueEmptyText.Text = WireText.T("Nothing's queued yet. Play an album or a playlist, or add songs from their menus.");
        JumpButton.Content = WireText.T("Jump to current song");
        LoadEarlierButton.Content = WireText.T("Load earlier songs");
        LoadMoreButton.Content = WireText.T("Load more songs");
    }

    public void Show(SidePane pane)
    {
        _active = pane != SidePane.None;
        Lyrics.Active = pane == SidePane.Lyrics;
        if (!_active) return;
        Pane = pane;
        _choosing = true;
        Tabs.SelectedItem = pane == SidePane.Lyrics ? LyricsTab : QueueTab;
        _choosing = false;
        Apply();
    }

    private void Apply()
    {
        var queue = Pane == SidePane.Queue;
        QueueView.Visibility = queue ? Visibility.Visible : Visibility.Collapsed;
        Lyrics.Visibility = queue ? Visibility.Collapsed : Visibility.Visible;
        Lyrics.Active = _active && !queue;
        UpdateHeaderVisibility();
        if (queue) _ = RefreshQueueAsync(scroll: true);
    }

    private void OnTabChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        if (_choosing || sender.SelectedItem?.Tag is not string tag) return;
        Pane = tag == "Lyrics" ? SidePane.Lyrics : SidePane.Queue;
        Session.Window.SetPane(Pane);
    }

    private void OnClose(object sender, RoutedEventArgs args) => Session.Window.SetPane(SidePane.None);

    private void OnQueueMenuOpening(object? sender, object args)
    {
        AutoplayItem.IsChecked = Session.Config?.AutoplayRadio == true;
        AutoplayItem.IsEnabled = Session.Daemon.Connected
            && Session.ConfigView?.Locks.Any(entry => entry.Key == SettingKey.AutoplayRadio) != true;
        UiText.Apply(QueueMenuFlyout);
    }

    private void OnToggleAutoplay(object sender, RoutedEventArgs args) =>
        _ = Session.Edit(new ConfigEdit { AutoplayRadio = AutoplayItem.IsChecked });

    private async Task RefreshQueueAsync(bool scroll = false, bool force = false, uint? explicitOffset = null)
    {
        if (!_active || Pane != SidePane.Queue) return;
        if (_isDragging)
        {
            _pendingRefresh = true;
            return;
        }
        _pendingRefresh = false;
        if (!Session.Daemon.Connected)
        {
            _load?.Cancel();
            ClearQueueState();
            QueueEmpty.Visibility = Visibility.Visible;
            QueueEmptyText.Text = WireText.T("Connect to Kopuz to see what's playing next.");
            return;
        }
        var cachedQueue = Session.Daemon.State?.Queue;
        if (!force && explicitOffset is null && _hasSnapshot && _load is null && cachedQueue is not null && cachedQueue.Rev == _revision)
        {
            uint? cachedPos = cachedQueue.HasIndex ? cachedQueue.Index : null;
            if (CoversPosition(cachedPos))
            {
                if (cachedPos != _currentPosition || scroll)
                    ApplyCurrentPosition(cachedPos, scroll);
                return;
            }
        }
        _load?.Cancel();
        using var request = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
        _load = request;
        try
        {
            const int maxAttempts = 3;
            var state = Session.Daemon.State;
            QueueWindow? window = null;
            uint? position = null;
            for (var attempt = 0; attempt < maxAttempts; attempt++)
            {
                if (state is null || attempt > 0)
                {
                    state = await Session.Daemon.Api.GetPlayerStateAsync(
                        new GetPlayerStateRequest(),
                        cancellationToken: request.Token);
                    if (request.IsCancellationRequested) return;
                }
                position = state.Queue is { HasIndex: true } summary ? summary.Index : (uint?)null;
                var offset = explicitOffset ?? WindowOffset(position, state.Queue?.Length);
                var fetched = await Session.Daemon.Api.GetQueueAsync(
                    new Page { Offset = offset, Limit = QueueWindowSize },
                    cancellationToken: request.Token);
                if (request.IsCancellationRequested) return;
                var latest = Session.Daemon.State?.Queue;
                uint? latestPos = latest is { HasIndex: true } ? latest.Index : null;
                var revMatched = (state.Queue?.Rev ?? 0) == fetched.Rev;
                var emptyMismatch = fetched.Total > 0 && fetched.Items.Count == 0 && offset == 0;
                var liveAdvanced = latest is not null && (latest.Rev > fetched.Rev || (latest.Rev == fetched.Rev && latestPos != position));
                if (revMatched && !emptyMismatch && !liveAdvanced)
                {
                    window = fetched;
                    break;
                }
            }
            if (window is null) return;
            // If only the playhead or rev moved and the visible items are identical, update in-place so scroll never jumps.
            if (!force && explicitOffset is null && _hasSnapshot && SameWindow(window))
            {
                _revision = window.Rev;
                _totalCount = window.Total;
                ApplyCurrentPosition(position, scroll);
                UpdateWindowButtons();
                return;
            }
            var set = new TrackSet(TrackColumns.Queue)
            {
                OnPlay = item =>
                {
                    if (_moving) return;
                    ApplyCurrentPosition(item.QueuePosition, scroll: false);
                    Edit(new QueueEditRequest { Jump = new QueueEditRequest.Types.Jump { Index = item.QueuePosition ?? 0 } });
                },
                ExtraActions = (menu, item) =>
                {
                    Actions.Separate(menu);
                    var remove = Actions.Add(menu, "Remove from queue", "\uE711", () =>
                    {
                        if (_moving) return;
                        Edit(new QueueEditRequest
                        {
                            Remove = new QueueEditRequest.Types.Remove { Index = item.QueuePosition ?? 0 },
                        });
                    });
                    remove.IsEnabled = !_moving && !item.Playing;
                },
            };
            TrackItem? current = null;
            // QueueWindow.Items is in play order; each entry carries its play-order QueuePosition.
            foreach (var entry in window.Items)
            {
                var item = new TrackItem(entry.Track, set, (int)entry.Index) { QueuePosition = entry.Index };
                item.Playing = position is { } currentIndex && entry.Index == currentIndex;
                if (item.Playing) current = item;
                set.Items.Add(item);
            }
            _queue = set;
            _revision = window.Rev;
            _totalCount = window.Total;
            _windowOffset = window.Offset;
            _currentPosition = position;
            _hasSnapshot = true;
            QueueList.ItemsSource = set.Items;
            QueueEmpty.Visibility = window.Total == 0 ? Visibility.Visible : Visibility.Collapsed;
            QueueEmptyText.Text = WireText.T("Nothing's queued yet. Play an album or a playlist, or add songs from their menus.");
            UpdateSaveEnabled();
            UpdateSummary(current);
            UpdateWindowButtons();
            if (scroll && current is not null) QueueList.ScrollIntoView(current, ScrollIntoViewAlignment.Leading);
        }
        catch (RpcException error) when (!request.IsCancellationRequested)
        {
            ClearQueueState();
            QueueEmpty.Visibility = Visibility.Visible;
            QueueEmptyText.Text = Session.DescribeError(error);
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException)
        {
        }
        finally
        {
            if (ReferenceEquals(_load, request)) _load = null;
        }
    }

    private bool SameWindow(QueueWindow window)
    {
        if (window.Total != _totalCount || window.Offset != _windowOffset || window.Items.Count != _queue.Items.Count)
            return false;
        for (var i = 0; i < window.Items.Count; i++)
        {
            var entry = window.Items[i];
            var existing = _queue.Items[i];
            if (existing.QueuePosition != entry.Index || existing.Key != entry.Track.Key) return false;
        }
        return true;
    }

    private void UpdateWindowButtons()
    {
        LoadEarlierButton.Visibility = _hasSnapshot && _windowOffset > 0 ? Visibility.Visible : Visibility.Collapsed;
        LoadMoreButton.Visibility = _hasSnapshot && _windowOffset + (uint)_queue.Items.Count < _totalCount ? Visibility.Visible : Visibility.Collapsed;
    }

    private async void OnLoadEarlier(object sender, RoutedEventArgs args)
    {
        if (_windowOffset == 0) return;
        var nextOffset = _windowOffset > QueueWindowSize ? _windowOffset - QueueWindowSize : 0;
        await RefreshQueueAsync(force: true, explicitOffset: nextOffset);
    }

    private async void OnLoadMore(object sender, RoutedEventArgs args)
    {
        var end = _windowOffset + (uint)_queue.Items.Count;
        if (end >= _totalCount) return;
        await RefreshQueueAsync(force: true, explicitOffset: end);
    }

    private TrackItem? _current;

    private void UpdateSummary(TrackItem? current)
    {
        _current = current;
        var items = _queue.Items;
        Summary.Visibility = _totalCount > 0 ? Visibility.Visible : Visibility.Collapsed;
        var complete = _windowOffset == 0 && _windowOffset + (uint)items.Count >= _totalCount;
        var currentIndex = current is null ? -1 : items.IndexOf(current);
        ulong left = 0;
        if (complete)
        {
            var remaining = currentIndex < 0 ? items : items.Skip(currentIndex);
            left = (ulong)remaining.Where(item => item.Track.HasDurationMs).Sum(item => (decimal)item.Track.DurationMs);
        }
        var place = _currentPosition is { } pos
            ? $"{pos + 1:N0} / {_totalCount:N0}"
            : Format.Count(_totalCount, "song");
        var detail = complete
            ? (left > 0 ? (current is null ? Format.Length(left) : $"{Format.Length(left)} {WireText.T("left")}") : null)
            : WireText.F("Showing { $count }", items.Count.ToString("N0"));
        SummaryText.Text = Format.Join(place, detail);
        JumpButton.Visibility = _currentPosition is null ? Visibility.Collapsed : Visibility.Visible;
    }

    private void OnJumpToCurrent(object sender, RoutedEventArgs args)
    {
        if (_current is not null) QueueList.ScrollIntoView(_current, ScrollIntoViewAlignment.Leading);
        else _ = RefreshQueueAsync(scroll: true, force: true);
    }

    private void OnQueueDragOver(object sender, DragEventArgs args)
    {
        if (!TrackDrag.IsOwnDrag(args.DataView)) return;
        args.AcceptedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Copy;
        args.DragUIOverride.Caption = TrackDrag.Items.Count == 1
            ? WireText.T("Add to Up next")
            : WireText.F("Add { $count } songs to Up next", TrackDrag.Items.Count.ToString());
    }

    /// <summary>Dropped songs go in where they land: before the row under the pointer's upper half, after its lower half.</summary>
    private void OnQueueDrop(object sender, DragEventArgs args)
    {
        if (!TrackDrag.IsOwnDrag(args.DataView) || _moving) return;
        var keys = TrackDrag.Items.Select(item => item.Key).ToList();
        var y = args.GetPosition(QueueList).Y;
        var index = _queue.Items.Count > 0
            ? (_queue.Items[^1].QueuePosition ?? _windowOffset + (uint)_queue.Items.Count - 1) + 1
            : _totalCount;
        for (var at = 0; at < _queue.Items.Count; at++)
        {
            if (QueueList.ContainerFromIndex(at) is not FrameworkElement container) continue;
            var top = container.TransformToVisual(QueueList).TransformPoint(new Windows.Foundation.Point(0, 0)).Y;
            if (y < top + container.ActualHeight / 2)
            {
                index = _queue.Items[at].QueuePosition ?? _windowOffset + (uint)at;
                break;
            }
        }
        var insert = new QueueEditRequest.Types.Insert { Index = index };
        insert.Keys.AddRange(keys);
        Edit(new QueueEditRequest { Insert = insert });
        args.Handled = true;
    }

    private void Edit(QueueEditRequest edit)
    {
        if (Session.Daemon.Connected) Session.Daemon.EditQueue(edit);
    }

    private void OnQueueClick(object sender, ItemClickEventArgs args)
    {
        if (args.ClickedItem is TrackItem item) item.Owner.Play(item);
    }

    private void OnDragStarting(object sender, DragItemsStartingEventArgs args)
    {
        _isDragging = true;
    }

    private async void OnDragCompleted(ListViewBase sender, DragItemsCompletedEventArgs args)
    {
        _isDragging = false;
        var pending = _pendingRefresh;
        _pendingRefresh = false;
        if (_moving || !Session.Daemon.Connected)
        {
            if (pending) _ = RefreshQueueAsync();
            return;
        }
        if (args.Items.FirstOrDefault() is not TrackItem item || item.QueuePosition is not uint from)
        {
            if (pending) _ = RefreshQueueAsync();
            return;
        }
        var set = _queue;
        var rows = set.Items.OfType<TrackItem>().Where(row => row.QueuePosition is not null).ToList();
        // The daemon's positions in order; a row's slot in this list is where it now sits in the queue.
        var positions = rows.Select(row => row.QueuePosition!.Value).Order().ToList();
        var index = rows.IndexOf(item);
        if (index < 0 || positions[index] == from)
        {
            if (pending) _ = RefreshQueueAsync();
            return;
        }
        _moving = true;
        QueueList.CanReorderItems = false;
        var refreshed = false;
        try
        {
            var ok = await Session.Daemon.TryEditQueueAsync(new QueueEditRequest
            {
                Move = new QueueEditRequest.Types.Move { From = from, To = positions[index] },
            });
            if (ok)
            {
                // Commit the new positions and current pointer after the daemon accepted the move.
                if (ReferenceEquals(_queue, set))
                {
                    for (var slot = 0; slot < rows.Count; slot++)
                    {
                        rows[slot].QueuePosition = positions[slot];
                        rows[slot].SetIndex((int)positions[slot]);
                        if (rows[slot].Playing) _currentPosition = positions[slot];
                    }
                    UpdateSummary(_current);
                }
            }
            else
            {
                refreshed = true;
                await RefreshQueueAsync(force: true);
            }
        }
        catch (Exception)
        {
            refreshed = true;
            await RefreshQueueAsync(force: true);
        }
        finally
        {
            _moving = false;
            QueueList.CanReorderItems = true;
            if (_pendingRefresh || (pending && !refreshed))
            {
                _pendingRefresh = false;
                _ = RefreshQueueAsync();
            }
        }
    }

    private void OnShuffleUpcoming(object sender, RoutedEventArgs args) =>
        Edit(new QueueEditRequest { ShuffleUpcoming = new QueueEditRequest.Types.ShuffleUpcoming() });

    private async void OnClearUpcoming(object sender, RoutedEventArgs args)
    {
        try
        {
            if (!await Dialogs.ConfirmDestructiveAsync("Clear upcoming queue?", "This removes all upcoming songs from the queue.", "Clear")) return;
            Edit(new QueueEditRequest { ClearUpcoming = new QueueEditRequest.Types.ClearUpcoming() });
        }
        catch (Exception)
        {
        }
    }

    private void OnRestoreQueue(object sender, RoutedEventArgs args) =>
        Edit(new QueueEditRequest { UndoReplace = new QueueEditRequest.Types.UndoReplace() });

    private void OnSaveQueue(object sender, RoutedEventArgs args) => _ = SaveQueueAsync();

    private async Task SaveQueueAsync()
    {
        var expectedRev = _revision;
        var expectedTotal = _totalCount;
        if (expectedTotal == 0) return;
        if (_windowOffset == 0 && _queue.Items.Count == expectedTotal)
        {
            await Actions.CreatePlaylistAsync(_queue.Items.Select(item => item.Key));
            return;
        }
        const int maxAttempts = 3;
        List<string>? complete = null;
        try
        {
            for (var attempt = 0; attempt < maxAttempts; attempt++)
            {
                if (expectedTotal == 0) return;
                var keys = new List<string>((int)Math.Min(expectedTotal, 100_000));
                uint offset = 0;
                var changed = false;
                while (offset < expectedTotal)
                {
                    var page = await Session.Daemon.Api.GetQueueAsync(
                        new Page { Offset = offset, Limit = QueueSavePageSize },
                        cancellationToken: Session.Lifetime);
                    if (offset == 0)
                    {
                        expectedRev = page.Rev;
                        expectedTotal = page.Total;
                        if (expectedTotal == 0) return;
                    }
                    else if (page.Rev != expectedRev || page.Total != expectedTotal)
                    {
                        expectedRev = page.Rev;
                        expectedTotal = page.Total;
                        changed = true;
                        break;
                    }
                    if (page.Items.Count == 0)
                    {
                        changed = true;
                        break;
                    }
                    foreach (var entry in page.Items) keys.Add(entry.Track.Key);
                    offset += (uint)page.Items.Count;
                }
                if (!changed && keys.Count == expectedTotal)
                {
                    complete = keys;
                    break;
                }
            }
        }
        catch (RpcException error) when (!Session.Lifetime.IsCancellationRequested)
        {
            Session.Error(error);
            return;
        }
        catch (OperationCanceledException)
        {
            return;
        }
        if (complete is null)
        {
            Session.Notify("The queue changed while saving. Try again.", InfoBarSeverity.Warning);
            return;
        }
        await Actions.CreatePlaylistAsync(complete);
    }
}
