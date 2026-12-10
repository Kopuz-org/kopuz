using System.Collections.ObjectModel;
using System.Runtime.InteropServices.WindowsRuntime;
using Grpc.Core;
using Microsoft.UI.Xaml.Data;
using Windows.Foundation;

namespace Kopuz;

/// <summary>A list that reads its next page from the daemon when the view scrolls near its end.</summary>
public sealed class Feed<T> : ObservableCollection<T>, ISupportIncrementalLoading
{
    private readonly Func<uint, CancellationToken, Task<(IReadOnlyList<T> Items, bool More)>> _read;
    private readonly CancellationToken _token;
    private bool _loading;

    internal Feed(Func<uint, CancellationToken, Task<(IReadOnlyList<T> Items, bool More)>> read, CancellationToken token)
    {
        _read = read;
        _token = token;
    }

    public bool HasMoreItems { get; private set; } = true;

    /// <summary>The total the daemon reported, when it reports one.</summary>
    public uint? Total { get; set; }

    public event Action? PageLoaded;
    public event Action<RpcException>? Failed;

    public IAsyncOperation<LoadMoreItemsResult> LoadMoreItemsAsync(uint count) =>
        AsyncInfo.Run(async _ => new LoadMoreItemsResult { Count = await LoadNextAsync() });

    public async Task<uint> LoadNextAsync()
    {
        if (_loading || !HasMoreItems || _token.IsCancellationRequested) return 0;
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
            if (!_token.IsCancellationRequested) Failed?.Invoke(error);
            return 0;
        }
        catch (OperationCanceledException)
        {
            HasMoreItems = false;
            return 0;
        }
        finally
        {
            _loading = false;
        }
    }
}
