using System.Collections.ObjectModel;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices.WindowsRuntime;
using Grpc.Core;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Data;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;

namespace Kopuz;

/// <summary>A feed a cached page can hand a fresh token when it is visited again.</summary>
internal interface IResumableFeed
{
    void Resume(CancellationToken token);
}

/// <summary>A feed a scrolling list can ask for its next page without knowing its item type.</summary>
internal interface IIncrementalFeed : IResumableFeed
{
    bool HasMoreItems { get; }
    bool IsLoading { get; }
    string? LastError { get; }
    event Action? LoadingChanged;
    Task<uint> LoadNextAsync();
    Task<uint> RetryAsync();
}

/// <summary>A list that reads its next page from the daemon when the view scrolls near its end.</summary>
public sealed class Feed<T> : ObservableCollection<T>, ISupportIncrementalLoading, IIncrementalFeed
{
    private readonly Func<uint, CancellationToken, Task<(IReadOnlyList<T> Items, bool More)>> _read;
    private readonly DispatcherQueue? _ui;
    private CancellationToken _token;
    private int _generation;
    private Task<uint>? _inFlight;
    /// <summary>A read was cancelled by leaving the page or failed transiently, so a resumed feed may read on.</summary>
    private bool _cutShort;

    internal Feed(Func<uint, CancellationToken, Task<(IReadOnlyList<T> Items, bool More)>> read, CancellationToken token)
    {
        _read = read;
        _ui = DispatcherQueue.GetForCurrentThread();
        _token = token;
    }

    public bool HasMoreItems { get; private set; } = true;
    public bool IsLoading { get; private set; }
    public string? LastError { get; private set; }

    /// <summary>Leaving the page cancelled the old token; a revisit reads the remaining pages with this one.</summary>
    void IResumableFeed.Resume(CancellationToken token)
    {
        var wasLoading = IsLoading;
        _token = token;
        _generation++;
        // An old visit's read may still be settling; let the resumed visit read without waiting on it.
        _inFlight = null;
        IsLoading = false;
        if (!_cutShort)
        {
            if (wasLoading) LoadingChanged?.Invoke();
            return;
        }
        _cutShort = false;
        LastError = null;
        HasMoreItems = true;
        LoadingChanged?.Invoke();
    }

    /// <summary>The total the daemon reported, when it reports one.</summary>
    public uint? Total { get; set; }

    public event Action? PageLoaded;
    public event Action? LoadingChanged;
    public event Action<RpcException>? Failed;

    public IAsyncOperation<LoadMoreItemsResult> LoadMoreItemsAsync(uint count) =>
        AsyncInfo.Run(async _ => new LoadMoreItemsResult { Count = await LoadNextAsync() });

    public Task<uint> LoadNextAsync()
    {
        if (_inFlight is { } pending) return pending;
        if (!HasMoreItems) return Task.FromResult(0u);
        if (_token.IsCancellationRequested)
        {
            _cutShort = true;
            return Task.FromResult(0u);
        }
        var task = LoadPageAsync();
        if (!task.IsCompleted) _inFlight = task;
        return task;
    }

    /// <summary>Reopens a feed whose last read failed and asks for the next page again.</summary>
    public Task<uint> RetryAsync()
    {
        if (_inFlight is { } pending) return pending;
        if (_token.IsCancellationRequested)
        {
            _cutShort = true;
            return Task.FromResult(0u);
        }
        _cutShort = false;
        LastError = null;
        HasMoreItems = true;
        LoadingChanged?.Invoke();
        return LoadNextAsync();
    }

    private async Task<uint> LoadPageAsync()
    {
        var token = _token;
        var generation = _generation;
        if (token.IsCancellationRequested)
        {
            await RunOnUiAsync(() =>
            {
                if (generation == _generation)
                {
                    _cutShort = true;
                    _inFlight = null;
                    IsLoading = false;
                    LoadingChanged?.Invoke();
                }
                return 0u;
            });
            return 0;
        }
        try
        {
            var offset = await RunOnUiAsync(() =>
            {
                IsLoading = true;
                LastError = null;
                LoadingChanged?.Invoke();
                return (uint)Count;
            });
            var (items, more) = await _read(offset, token).ConfigureAwait(false);
            return await RunOnUiAsync(() =>
            {
                if (generation != _generation) return 0u;
                IsLoading = false;
                if (token.IsCancellationRequested)
                {
                    HasMoreItems = false;
                    _cutShort = true;
                    _inFlight = null;
                    LoadingChanged?.Invoke();
                    return 0u;
                }
                foreach (var item in items) Add(item);
                HasMoreItems = more && items.Count > 0;
                _inFlight = null;
                LoadingChanged?.Invoke();
                PageLoaded?.Invoke();
                return (uint)items.Count;
            });
        }
        catch (RpcException error)
        {
            await RunOnUiAsync(() =>
            {
                if (generation != _generation) return 0u;
                IsLoading = false;
                HasMoreItems = false;
                _cutShort = true;
                _inFlight = null;
                if (!token.IsCancellationRequested)
                {
                    LastError = Session.DescribeError(error);
                    LoadingChanged?.Invoke();
                    Failed?.Invoke(error);
                }
                else
                {
                    LoadingChanged?.Invoke();
                }
                return 0u;
            });
            return 0;
        }
        catch (OperationCanceledException)
        {
            await RunOnUiAsync(() =>
            {
                if (generation != _generation) return 0u;
                IsLoading = false;
                HasMoreItems = false;
                _cutShort = true;
                _inFlight = null;
                LoadingChanged?.Invoke();
                return 0u;
            });
            return 0;
        }
        catch
        {
            await RunOnUiAsync(() =>
            {
                if (generation == _generation)
                {
                    IsLoading = false;
                    _inFlight = null;
                    LoadingChanged?.Invoke();
                }
                return 0u;
            });
            throw;
        }
    }

    private Task<TResult> RunOnUiAsync<TResult>(Func<TResult> action, DispatcherQueuePriority priority = DispatcherQueuePriority.Normal)
    {
        if (priority == DispatcherQueuePriority.Normal && (_ui is null || _ui.HasThreadAccess))
            return Task.FromResult(action());
        if (_ui is null) return Task.FromResult(action());
        var done = new TaskCompletionSource<TResult>(TaskCreationOptions.RunContinuationsAsynchronously);
        if (!_ui.TryEnqueue(priority, () =>
        {
            try { done.SetResult(action()); }
            catch (Exception error) { done.SetException(error); }
        }))
        {
            done.SetResult(default!);
        }
        return done.Task;
    }
}

/// <summary>Watches a ListView or GridView's internal ScrollViewer so paged feeds always load as the user scrolls.</summary>
internal static class FeedScroll
{
    private static readonly ConditionalWeakTable<ListViewBase, object> Attached = new();

    public static void Attach(ListViewBase list)
    {
        if (Attached.TryGetValue(list, out _)) return;
        Attached.Add(list, new object());
        ScrollViewer? scroller = null;

        void TryLoadMore()
        {
            if (scroller is null || list.ItemsSource is not IIncrementalFeed { HasMoreItems: true } feed) return;
            if (!NearEnd(scroller)) return;
            _ = LoadAndCheckAsync(feed);
        }

        async Task LoadAndCheckAsync(IIncrementalFeed feed)
        {
            var added = await feed.LoadNextAsync();
            if (added == 0 || !feed.HasMoreItems || !ReferenceEquals(list.ItemsSource, feed)) return;
            // Let the ScrollViewer update its ScrollableHeight before deciding whether another page is needed.
            list.DispatcherQueue?.TryEnqueue(() =>
            {
                if (ReferenceEquals(list.ItemsSource, feed)) TryLoadMore();
            });
        }

        void OnViewChanged(object? sender, ScrollViewerViewChangedEventArgs args)
        {
            ScrollActivity.Mark();
            TryLoadMore();
        }

        void Bind()
        {
            var found = FindScrollViewer(list);
            if (ReferenceEquals(found, scroller))
            {
                TryLoadMore();
                return;
            }
            if (scroller is not null) scroller.ViewChanged -= OnViewChanged;
            scroller = found;
            if (scroller is not null)
            {
                scroller.ViewChanged += OnViewChanged;
                TryLoadMore();
            }
        }

        list.Loaded += (_, _) => Bind();
        list.SizeChanged += (_, _) => TryLoadMore();
        list.RegisterPropertyChangedCallback(ItemsControl.ItemsSourceProperty, (_, _) => Bind());
        if (list.IsLoaded) Bind();
    }

    private static bool NearEnd(ScrollViewer scroller)
    {
        if (scroller.ViewportHeight <= 0) return false;
        var remaining = scroller.ScrollableHeight - scroller.VerticalOffset;
        return remaining <= Math.Max(scroller.ViewportHeight * 2.5, 600);
    }

    public static ScrollViewer? FindScrollViewer(DependencyObject root)
    {
        var count = VisualTreeHelper.GetChildrenCount(root);
        for (var index = 0; index < count; index++)
        {
            var child = VisualTreeHelper.GetChild(root, index);
            if (child is ScrollViewer scroller) return scroller;
            if (FindScrollViewer(child) is { } nested) return nested;
        }
        return null;
    }
}
