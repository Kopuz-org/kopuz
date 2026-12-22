using Grpc.Core;
using Kopuz.V1;

namespace Kopuz;

/// <summary>The star ratings kopuzd keeps, read once per connection and updated as the user rates.</summary>
internal static partial class Session
{
    private static Dictionary<string, uint> _ratings = new();
    private static Dictionary<string, uint> _ratingEdits = new();
    private static bool _ratingsLoaded;
    private static bool _ratingsLoading;
    private static long _ratingsSourceGeneration;
    private static long _ratingsLoadGeneration;

    public static event Action<string>? RatingChanged;
    public static event Action? RatingsLoaded;

    public static bool RatingsKnown => _ratingsLoaded;

    public static uint Rating(string key)
    {
        if (!_ratingsLoaded && !_ratingsLoading) _ = LoadRatingsAsync();
        return _ratings.TryGetValue(key, out var stars) ? stars : 0;
    }

    private static void InvalidateRatings()
    {
        _ratingsSourceGeneration++;
        _ratingsLoadGeneration++;
        _ratingsLoading = false;
        _ratingsLoaded = false;
        _ratings = new Dictionary<string, uint>();
        _ratingEdits = new Dictionary<string, uint>();
    }

    /// <summary>Refreshes cached ratings after library invalidation without invalidating in-flight same-source writes.</summary>
    private static void RefreshRatingsOnLibrary()
    {
        if (!_ratingsLoaded && !_ratingsLoading) return;
        _ = LoadRatingsAsync();
    }

    private static async Task LoadRatingsAsync()
    {
        var sourceGen = _ratingsSourceGeneration;
        var loadGen = ++_ratingsLoadGeneration;
        _ratingsLoading = true;
        _ratingEdits = new Dictionary<string, uint>();
        try
        {
            var stats = await Daemon.Api.GetStatsAsync(new GetStatsRequest(), cancellationToken: Lifetime);
            if (sourceGen != _ratingsSourceGeneration || loadGen != _ratingsLoadGeneration) return;
            var merged = new Dictionary<string, uint>(stats.Ratings);
            foreach (var (key, stars) in _ratingEdits)
            {
                if (stars == 0) merged.Remove(key);
                else merged[key] = stars;
            }
            _ratings = merged;
            _ratingEdits.Clear();
            _ratingsLoaded = true;
            _ratingsLoading = false;
            RatingsLoaded?.Invoke();
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException)
        {
            if (sourceGen == _ratingsSourceGeneration && loadGen == _ratingsLoadGeneration)
            {
                _ratingsLoading = false;
            }
        }
    }

    public static async Task RateAsync(string key, uint stars)
    {
        var sourceGen = _ratingsSourceGeneration;
        var hadPrevious = _ratings.TryGetValue(key, out var previous);

        // Apply optimistically so menus and badges feel instant, rolling back on error.
        if (stars == 0) _ratings.Remove(key);
        else _ratings[key] = stars;
        if (_ratingsLoading || !_ratingsLoaded) _ratingEdits[key] = stars;
        RatingChanged?.Invoke(key);

        var ok = await Try(token => Daemon.Api.SetStarRatingAsync(new StarRatingRequest { Key = key, Stars = stars }, cancellationToken: token).ResponseAsync);
        if (sourceGen != _ratingsSourceGeneration) return;
        if (!ok)
        {
            if (hadPrevious) _ratings[key] = previous;
            else _ratings.Remove(key);
            _ratingEdits.Remove(key);
            RatingChanged?.Invoke(key);
        }
    }
}
