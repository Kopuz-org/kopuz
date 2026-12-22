using Grpc.Core;
using Kopuz.V1;

namespace Kopuz;

/// <summary>The star ratings kopuzd keeps, read once per connection and updated as the user rates.</summary>
internal static partial class Session
{
    private static Dictionary<string, uint> _ratings = new(StringComparer.Ordinal);
    private static Dictionary<string, uint> _confirmedRatings = new(StringComparer.Ordinal);
    private static readonly Dictionary<string, (long EditId, uint Stars)> InFlightRatings = new(StringComparer.Ordinal);
    private static long _ratingEditId;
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
        _ratings = new Dictionary<string, uint>(StringComparer.Ordinal);
        _confirmedRatings = new Dictionary<string, uint>(StringComparer.Ordinal);
        InFlightRatings.Clear();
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
        try
        {
            var stats = await Daemon.Api.GetStatsAsync(new GetStatsRequest(), cancellationToken: Lifetime);
            if (sourceGen != _ratingsSourceGeneration || loadGen != _ratingsLoadGeneration) return;
            _confirmedRatings = new Dictionary<string, uint>(stats.Ratings, StringComparer.Ordinal);
            var merged = new Dictionary<string, uint>(stats.Ratings, StringComparer.Ordinal);
            // Preserve optimistic state for keys whose SetStarRating RPC is still in flight.
            foreach (var (key, (_, stars)) in InFlightRatings)
            {
                if (stars == 0) merged.Remove(key);
                else merged[key] = stars;
            }
            _ratings = merged;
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
        var editId = ++_ratingEditId;

        // Apply optimistically so menus and badges feel instant, rolling back to confirmed state on error.
        if (stars == 0) _ratings.Remove(key);
        else _ratings[key] = stars;
        InFlightRatings[key] = (editId, stars);
        RatingChanged?.Invoke(key);

        var ok = await Try(token => Daemon.Api.SetStarRatingAsync(new StarRatingRequest { Key = key, Stars = stars }, cancellationToken: token).ResponseAsync);
        if (sourceGen != _ratingsSourceGeneration) return;
        if (!InFlightRatings.TryGetValue(key, out var latest) || latest.EditId != editId) return;
        InFlightRatings.Remove(key);
        if (ok)
        {
            if (stars == 0)
            {
                _confirmedRatings.Remove(key);
                _ratings.Remove(key);
            }
            else
            {
                _confirmedRatings[key] = stars;
                _ratings[key] = stars;
            }
            return;
        }
        if (_confirmedRatings.TryGetValue(key, out var confirmed) && confirmed > 0) _ratings[key] = confirmed;
        else _ratings.Remove(key);
        RatingChanged?.Invoke(key);
    }
}
