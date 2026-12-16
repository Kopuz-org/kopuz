using System.Collections.ObjectModel;
using System.Runtime.InteropServices.WindowsRuntime;
using Grpc.Core;
using Microsoft.UI.Xaml.Data;
using Windows.Foundation;

namespace Kopuz;

/// <summary>A list that reads its next page from the daemon when the view scrolls near its end.</summary>
/// <summary>A feed a cached page can hand a fresh token when it is visited again.</summary>
internal interface IResumableFeed
{
    void Resume(CancellationToken token);
}

public sealed class Feed<T> : ObservableCollection<T>, ISupportIncrementalLoading, IResumableFeed
{
    private readonly Func<uint, CancellationToken, Task<(IReadOnlyList<T> Items, bool More)>> _read;
    private CancellationToken _token;
    private bool _loading;
    /// <summary>A read was cancelled by leaving the page, not ended by the daemon, so a resumed feed may read on.</summary>
    private bool _cutShort;

    internal Feed(Func<uint, CancellationToken, Task<(IReadOnlyList<T> Items, bool More)>> read, CancellationToken token)
    {
        _read = read;
        _token = token;
    }

    public bool HasMoreItems { get; private set; } = true;

    /// <summary>Leaving the page cancelled the old token; a revisit reads the remaining pages with this one.</summary>
    void IResumableFeed.Resume(CancellationToken token)
    {
        _token = token;
        if (!_cutShort) return;
        _cutShort = false;
        HasMoreItems = true;
    }

    /// <summary>The total the daemon reported, when it reports one.</summary>
    public uint? Total { get; set; }

    public event Action? PageLoaded;
    public event Action<RpcException>? Failed;

    public IAsyncOperation<LoadMoreItemsResult> LoadMoreItemsAsync(uint count) =>
        AsyncInfo.Run(async _ => new LoadMoreItemsResult { Count = await LoadNextAsync() });

    public async Task<uint> LoadNextAsync()
    {
        if (_loading || !HasMoreItems) return 0;
        if (_token.IsCancellationRequested)
        {
            _cutShort = true;
            return 0;
        }
        _loading = true;
        try
        {
            var (items, more) = await _read((uint)Count, _token);
            if (_token.IsCancellationRequested) return 0;
            foreach (var item in items) Add(item);
            HasMoreItems = more && items.Count > 0;
            PageLoaded?.Invoke();
            return (uint)items.Count;
        }
        catch (RpcException error)
        {
            HasMoreItems = false;
            _cutShort = _token.IsCancellationRequested;
            if (!_token.IsCancellationRequested) Failed?.Invoke(error);
            return 0;
        }
        catch (OperationCanceledException)
        {
            HasMoreItems = false;
            _cutShort = true;
            return 0;
        }
        finally
        {
            _loading = false;
        }
    }
}
