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

    public SidePanel()
    {
        InitializeComponent();
        Session.Daemon.QueueChanged += () => _ = RefreshQueueAsync();
        Session.Daemon.TrackChanged += () => _ = RefreshQueueAsync();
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
            QueueList.ItemsSource = null;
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
            var order = queue.Shuffle && queue.ShuffleOrder.Count > 0
                ? queue.ShuffleOrder.ToList()
                : Enumerable.Range(0, queue.Items.Count).Select(index => (uint)index).ToList();
            var set = new TrackSet(TrackColumns.Queue)
            {
                OnPlay = item => Edit(new QueueEditRequest { Jump = new QueueEditRequest.Types.Jump { Index = item.QueuePosition ?? 0 } }),
                ExtraActions = (menu, item) =>
                {
                    Actions.Separate(menu);
                    Actions.Add(menu, "Remove from queue", "", () => Edit(new QueueEditRequest
                    {
                        Remove = new QueueEditRequest.Types.Remove { Index = item.QueuePosition ?? 0 },
                    }));
                },
            };
            TrackItem? current = null;
            for (var position = 0; position < order.Count; position++)
            {
                if (order[position] >= queue.Items.Count) continue;
                var item = new TrackItem(queue.Items[(int)order[position]], set, set.Items.Count) { QueuePosition = (uint)position };
                item.Playing = queue.HasPosition && position == queue.Position;
                if (item.Playing) current = item;
                set.Items.Add(item);
            }
            _queue = set;
            QueueList.ItemsSource = set.Items;
            QueueEmpty.Visibility = set.Items.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            QueueEmptyText.Text = "Nothing's queued yet. Play an album or a playlist, or add songs from their menus.";
            SaveQueueItem.IsEnabled = Session.CanEditPlaylists && set.Items.Count > 0;
            if (scroll && current is not null) QueueList.ScrollIntoView(current, ScrollIntoViewAlignment.Leading);
        }
        catch (RpcException error) when (!request.IsCancellationRequested)
        {
            QueueList.ItemsSource = null;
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

    private void Edit(QueueEditRequest edit)
    {
        if (Session.Daemon.Connected) Session.Daemon.EditQueue(edit);
    }

    private void OnQueueClick(object sender, ItemClickEventArgs args)
    {
        if (args.ClickedItem is TrackItem item) item.Owner.Play(item);
    }

    private void OnDragCompleted(ListViewBase sender, DragItemsCompletedEventArgs args)
    {
        if (args.Items.FirstOrDefault() is not TrackItem item || item.QueuePosition is not uint from) return;
        var to = _queue.Items.IndexOf(item);
        if (to < 0 || to == from) return;
        Edit(new QueueEditRequest { Move = new QueueEditRequest.Types.Move { From = from, To = (uint)to } });
    }

    private void OnShuffleUpcoming(object sender, RoutedEventArgs args) =>
        Edit(new QueueEditRequest { ShuffleUpcoming = new QueueEditRequest.Types.ShuffleUpcoming() });

    private void OnClearUpcoming(object sender, RoutedEventArgs args) =>
        Edit(new QueueEditRequest { ClearUpcoming = new QueueEditRequest.Types.ClearUpcoming() });

    private void OnRestoreQueue(object sender, RoutedEventArgs args) =>
        Edit(new QueueEditRequest { UndoReplace = new QueueEditRequest.Types.UndoReplace() });

    private void OnSaveQueue(object sender, RoutedEventArgs args) =>
        _ = Actions.CreatePlaylistAsync(_queue.Items.Select(item => item.Key));
}
