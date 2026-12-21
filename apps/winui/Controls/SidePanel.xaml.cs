using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Controls;

/// <summary>The pane beside the page: the queue in play order, reorderable by drag, or the lyrics.</summary>
public sealed partial class SidePanel : UserControl
{
    private CancellationTokenSource? _load;
    private TrackSet _queue = new(TrackColumns.Queue);
    private ulong _revision;
    private bool _choosing;
    private bool _active;
    private bool _moving;
    private bool _hasSnapshot;

    public SidePanel()
    {
        InitializeComponent();
        Session.Daemon.QueueChanged += () => _ = RefreshQueueAsync();
        Session.Daemon.TrackChanged += () => _ = RefreshQueueAsync();
        Session.SourceChanged += UpdateSaveEnabled;
    }

    private void UpdateSaveEnabled() =>
        SaveQueueItem.IsEnabled = _hasSnapshot && Session.CanEditPlaylists && _queue.Items.Count > 0;

    private void ClearQueueState()
    {
        _hasSnapshot = false;
        _queue = new TrackSet(TrackColumns.Queue);
        _current = null;
        QueueList.ItemsSource = null;
        Summary.Visibility = Visibility.Collapsed;
        JumpButton.Visibility = Visibility.Collapsed;
        SaveQueueItem.IsEnabled = false;
    }

    public SidePane Pane { get; private set; } = SidePane.Queue;

    public bool HeaderVisible
    {
        get => Header.Visibility == Visibility.Visible;
        set => Header.Visibility = value ? Visibility.Visible : Visibility.Collapsed;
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
        QueueMenu.Visibility = queue ? Visibility.Visible : Visibility.Collapsed;
        Lyrics.Visibility = queue ? Visibility.Collapsed : Visibility.Visible;
        Lyrics.Active = _active && !queue;
        if (queue) _ = RefreshQueueAsync(scroll: true);
    }

    private void OnTabChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        if (_choosing || sender.SelectedItem?.Tag is not string tag) return;
        Pane = tag == "Lyrics" ? SidePane.Lyrics : SidePane.Queue;
        Session.Window.SetPane(Pane);
    }

    private void OnClose(object sender, RoutedEventArgs args) => Session.Window.SetPane(SidePane.None);

    private async Task RefreshQueueAsync(bool scroll = false)
    {
        _load?.Cancel();
        if (!_active || Pane != SidePane.Queue) return;
        if (!Session.Daemon.Connected)
        {
            ClearQueueState();
            QueueEmpty.Visibility = Visibility.Visible;
            QueueEmptyText.Text = "Connect to Kopuz to see what's playing next.";
            return;
        }
        using var request = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
        _load = request;
        try
        {
            var queue = await Session.Daemon.Api.GetQueueSnapshotAsync(new GetQueueSnapshotRequest(), cancellationToken: request.Token);
            if (request.IsCancellationRequested) return;
            _revision = queue.Rev;
            var set = new TrackSet(TrackColumns.Queue)
            {
                OnPlay = item =>
                {
                    if (_moving) return;
                    Edit(new QueueEditRequest { Jump = new QueueEditRequest.Types.Jump { Index = item.QueuePosition ?? 0 } });
                },
                ExtraActions = (menu, item) =>
                {
                    Actions.Separate(menu);
                    Actions.Add(menu, "Remove from queue", "", () =>
                    {
                        if (_moving) return;
                        Edit(new QueueEditRequest
                        {
                            Remove = new QueueEditRequest.Types.Remove { Index = item.QueuePosition ?? 0 },
                        });
                    });
                },
            };
            TrackItem? current = null;
            // QueueSnapshot.Items is already in play order; each row's index is its QueuePosition.
            for (var position = 0; position < queue.Items.Count; position++)
            {
                var item = new TrackItem(queue.Items[position], set, set.Items.Count) { QueuePosition = (uint)position };
                item.Playing = queue.HasPosition && position == queue.Position;
                if (item.Playing) current = item;
                set.Items.Add(item);
            }
            _queue = set;
            _hasSnapshot = true;
            QueueList.ItemsSource = set.Items;
            QueueEmpty.Visibility = set.Items.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            QueueEmptyText.Text = "Nothing's queued yet. Play an album or a playlist, or add songs from their menus.";
            UpdateSaveEnabled();
            UpdateSummary(current);
            if (scroll && current is not null) QueueList.ScrollIntoView(current, ScrollIntoViewAlignment.Leading);
        }
        catch (RpcException error) when (!request.IsCancellationRequested)
        {
            ClearQueueState();
            QueueEmpty.Visibility = Visibility.Visible;
            QueueEmptyText.Text = error.Status.Detail;
        }
        catch (RpcException)
        {
        }
        finally
        {
            if (ReferenceEquals(_load, request)) _load = null;
        }
    }

    private TrackItem? _current;

    private void UpdateSummary(TrackItem? current)
    {
        _current = current;
        var items = _queue.Items;
        Summary.Visibility = items.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        var remaining = current is null ? items : items.Skip(items.IndexOf(current));
        var left = (ulong)remaining.Where(item => item.Track.HasDurationMs).Sum(item => (decimal)item.Track.DurationMs);
        SummaryText.Text = current is null
            ? Format.Join(Format.Count(items.Count, "song"), Format.Length(left))
            : Format.Join($"{items.IndexOf(current) + 1} of {items.Count}", left > 0 ? $"{Format.Length(left)} left" : null);
        JumpButton.Visibility = current is null ? Visibility.Collapsed : Visibility.Visible;
    }

    private void OnJumpToCurrent(object sender, RoutedEventArgs args)
    {
        if (_current is not null) QueueList.ScrollIntoView(_current, ScrollIntoViewAlignment.Leading);
    }

    private void OnQueueDragOver(object sender, DragEventArgs args)
    {
        if (!TrackDrag.Active) return;
        args.AcceptedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Copy;
        args.DragUIOverride.Caption = TrackDrag.Items.Count == 1 ? "Add to Up next" : $"Add {TrackDrag.Items.Count} songs to Up next";
    }

    /// <summary>Dropped songs go in where they land: before the row under the pointer's upper half, after its lower half.</summary>
    private void OnQueueDrop(object sender, DragEventArgs args)
    {
        if (!TrackDrag.Active || _moving) return;
        var keys = TrackDrag.Items.Select(item => item.Key).ToList();
        var y = args.GetPosition(QueueList).Y;
        var index = (uint)_queue.Items.Count;
        for (var at = 0; at < _queue.Items.Count; at++)
        {
            if (QueueList.ContainerFromIndex(at) is not FrameworkElement container) continue;
            var top = container.TransformToVisual(QueueList).TransformPoint(new Windows.Foundation.Point(0, 0)).Y;
            if (y < top + container.ActualHeight / 2)
            {
                index = (uint)at;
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

    private async void OnDragCompleted(ListViewBase sender, DragItemsCompletedEventArgs args)
    {
        if (_moving || !Session.Daemon.Connected) return;
        if (args.Items.FirstOrDefault() is not TrackItem item || item.QueuePosition is not uint from) return;
        var set = _queue;
        var rows = set.Items.OfType<TrackItem>().Where(row => row.QueuePosition is not null).ToList();
        // The daemon's positions in order; a row's slot in this list is where it now sits in the queue.
        var positions = rows.Select(row => row.QueuePosition!.Value).Order().ToList();
        var index = rows.IndexOf(item);
        if (index < 0 || positions[index] == from) return;
        _moving = true;
        QueueList.CanReorderItems = false;
        try
        {
            var ok = await Session.Daemon.TryEditQueueAsync(new QueueEditRequest
            {
                Move = new QueueEditRequest.Types.Move { From = from, To = positions[index] },
            });
            if (ok)
            {
                // Commit the new positions only after the daemon accepted the move and no newer snapshot replaced this list.
                if (ReferenceEquals(_queue, set))
                    for (var slot = 0; slot < rows.Count; slot++) rows[slot].QueuePosition = positions[slot];
            }
            else
            {
                await RefreshQueueAsync();
            }
        }
        finally
        {
            _moving = false;
            QueueList.CanReorderItems = true;
        }
    }

    private void OnShuffleUpcoming(object sender, RoutedEventArgs args) =>
        Edit(new QueueEditRequest { ShuffleUpcoming = new QueueEditRequest.Types.ShuffleUpcoming() });

    private async void OnClearUpcoming(object sender, RoutedEventArgs args)
    {
        if (!await Dialogs.ConfirmAsync("Clear upcoming queue?", "This removes all upcoming songs from the queue.", "Clear")) return;
        Edit(new QueueEditRequest { ClearUpcoming = new QueueEditRequest.Types.ClearUpcoming() });
    }

    private void OnRestoreQueue(object sender, RoutedEventArgs args) =>
        Edit(new QueueEditRequest { UndoReplace = new QueueEditRequest.Types.UndoReplace() });

    private void OnSaveQueue(object sender, RoutedEventArgs args) =>
        _ = Actions.CreatePlaylistAsync(_queue.Items.Select(item => item.Key));
}
