using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Runtime.CompilerServices;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

public abstract class Observable : INotifyPropertyChanged
{
    public event PropertyChangedEventHandler? PropertyChanged;

    protected bool Set<T>(ref T field, T value, [CallerMemberName] string name = "")
    {
        if (EqualityComparer<T>.Default.Equals(field, value)) return false;
        field = value;
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));
        return true;
    }

    protected void Changed(string name) => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));
}

/// <summary>Which columns a track list shows.</summary>
public sealed record TrackColumns(bool Cover = true, bool Artist = true, bool Album = true, bool Number = false)
{
    public static readonly TrackColumns Library = new();
    public static readonly TrackColumns AlbumTracks = new(Cover: false, Album: false, Number: true);
    public static readonly TrackColumns Queue = new(Album: false);
}

/// <summary>One row of a track list: the wire row plus what the row shows about it now.</summary>
public sealed class TrackItem : Observable
{
    private bool _playing;
    private bool _favorite;
    private int _index;
    private string _number;
    private readonly string? _artKey;
    private string? _duration;

    public TrackItem(TrackInfo track, TrackSet owner, int index)
    {
        Track = track;
        Owner = owner;
        _index = index;
        _favorite = Session.IsFavorite(track.Key);
        _playing = Session.Daemon.Track?.Key == track.Key;
        _artKey = Art.For(track);
        _number = owner.Columns.Number && track.HasTrackNumber ? track.TrackNumber.ToString() : (index + 1).ToString();
        var hasArtistKey = false;
        var credits = track.Credits;
        for (var i = 0; i < credits.Count; i++)
        {
            if (credits[i].HasKey)
            {
                hasArtistKey = true;
                break;
            }
        }
        HasArtistKey = hasArtistKey;
    }

    internal TrackInfo Track { get; }
    internal TrackSet Owner { get; }
    internal bool HasArtistKey { get; }
    public int Index => _index;
    /// <summary>Where this row sits in a playlist, for remove and reorder.</summary>
    internal uint? PlaylistIndex { get; set; }
    /// <summary>Where this row sits in the queue's play order, for jump, move and remove.</summary>
    internal uint? QueuePosition { get; set; }
    internal string? Trailing { get; init; }

    internal void SetIndex(int index)
    {
        if (_index == index) return;
        _index = index;
        _number = Owner.Columns.Number && Track.HasTrackNumber ? Track.TrackNumber.ToString() : (index + 1).ToString();
        Changed(nameof(Index));
        Changed(nameof(Number));
    }

    internal void RefreshFavorite() => Favorite = Session.IsFavorite(Key);

    public string Title => Track.Title;
    public string Artist => Track.Artist;
    public string Album => Track.Album;
    public string Key => Track.Key;
    public string? ArtKey => _artKey;
    public bool Explicit => Track.Explicit;
    public bool Offline => Track.Offline;
    public TrackColumns Columns => Owner.Columns;
    public string Number => _number;
    public string Duration => _duration ??= Trailing ?? (Track.HasDurationMs && Track.DurationMs > 0 ? Format.Duration(Track.DurationMs) : "");

    public bool Playing { get => _playing; set => Set(ref _playing, value); }
    public bool Favorite { get => _favorite; set => Set(ref _favorite, value); }

    public override string ToString() => Format.Join(Title, Artist, Album, Duration);
}

/// <summary>A list of tracks and how to play from it: by its own context when it has one, else by its keys.</summary>
public class TrackSet
{
    internal TrackSet(TrackColumns? columns = null, Func<QueueContext>? context = null, ObservableCollection<TrackItem>? items = null)
    {
        Columns = columns ?? TrackColumns.Library;
        Context = context;
        Items = items ?? [];
    }

    public ObservableCollection<TrackItem> Items { get; }
    public TrackColumns Columns { get; }
    internal Func<QueueContext>? Context { get; }
    internal Action<TrackItem>? OnPlay { get; init; }
    internal Action<MenuFlyout, TrackItem>? ExtraActions { get; init; }

    internal TrackItem Add(TrackInfo track, uint? playlistIndex = null, string? trailing = null)
    {
        var item = new TrackItem(track, this, Items.Count) { PlaylistIndex = playlistIndex, Trailing = trailing };
        Items.Add(item);
        return item;
    }

    internal void Play(TrackItem item)
    {
        if (OnPlay is not null)
        {
            OnPlay(item);
            return;
        }
        var index = Context is not null
            ? (item.PlaylistIndex is { } playlistIndex ? (int)playlistIndex : item.Index)
            : Items.IndexOf(item);
        Play(index >= 0 ? index : item.Index);
    }

    internal void Play(int? index = null, bool? shuffle = null)
    {
        if (Items.Count == 0 && Context is null) return;
        var target = Context is not null ? Context() : new QueueContext { Tracks = Keys() };
        Session.Daemon.Play(target, index is { } i ? (uint)Math.Max(0, i) : null, shuffle: shuffle);
    }

    internal void Enqueue(QueueMode mode)
    {
        if (Context is not null) Session.Daemon.ChangeQueue(Context(), mode);
        else if (Items.Count > 0) Session.Daemon.ChangeQueue(new QueueContext { Tracks = Keys() }, mode);
    }

    internal QueueContext.Types.TrackKeys Keys(IEnumerable<TrackItem>? items = null)
    {
        var keys = new QueueContext.Types.TrackKeys();
        keys.Keys.AddRange((items ?? Items).Select(item => item.Key));
        return keys;
    }

    internal void Refresh()
    {
        var playing = Session.Daemon.Track?.Key;
        foreach (var item in Items)
        {
            item.Playing = item.Key == playing;
            item.Favorite = Session.IsFavorite(item.Key);
        }
    }

    internal void RefreshPlaying()
    {
        var playing = Session.Daemon.Track?.Key;
        foreach (var item in Items) item.Playing = item.Key == playing;
    }

    internal void RefreshFavorites()
    {
        foreach (var item in Items) item.Favorite = Session.IsFavorite(item.Key);
    }
}

/// <summary>A card in a grid or shelf: an album, artist, playlist, station, genre or catalog entry.</summary>
public sealed class Tile
{
    public string Title { get; init; } = "";
    public string Subtitle { get; init; } = "";
    public string? ArtKey { get; init; }
    public string Glyph { get; init; } = "\uE8D6";
    public bool Round { get; init; }
    /// <summary>A genre card's colour, with no cover.</summary>
    public Windows.UI.Color? Wash { get; init; }
    internal object? Value { get; init; }
    internal Action? Open { get; init; }
    internal Action? Play { get; init; }
    internal Action<MenuFlyout>? Menu { get; init; }

    public Visibility SubtitleVisibility => Subtitle.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    public override string ToString() => Format.Join(Title, Subtitle);
}

public sealed class LyricItem : Observable
{
    private bool _current;
    private bool _past;
    private long _position;

    internal LyricItem(LyricLine line, double size, bool romanize, ulong? end = null)
    {
        Line = line;
        Size = line.Background ? size * .8 : size;
        Romanized = romanize && line.HasRomanized && line.Romanized.Length > 0 ? line.Romanized : null;
        End = end;
    }

    internal LyricLine Line { get; }
    public double Size { get; }
    internal string? Romanized { get; }
    /// <summary>When the line stops being sung; an instrumental break fills over its whole span.</summary>
    internal ulong? End { get; }
    internal bool Interlude => Line.Text.Length == 0;
    public string Text => Line.Text.Length == 0 ? "♪" : Line.Text;
    public bool Current { get => _current; set => Set(ref _current, value); }
    public bool Past { get => _past; set => Set(ref _past, value); }
    /// <summary>The playhead, while this line is current, so its words can fill as they are sung.</summary>
    public long Position { get => _position; set => Set(ref _position, value); }

    public override string ToString() => Text;
}

public static class LyricStyle
{
    public static double Opacity(bool current, bool past) => current ? 1 : past ? .45 : .6;
}

/// <summary>A line under the search box: a recent query, a suggested query, or a song that plays when picked.</summary>
public sealed class SearchHit
{
    internal SearchHit(string text, TrackInfo? track = null, bool fromHistory = false)
    {
        Text = text;
        Track = track;
        FromHistory = fromHistory;
    }

    internal TrackInfo? Track { get; }
    public bool FromHistory { get; }
    public string Text { get; }
    public string Subtitle => Track is not null
        ? Format.Join(WireText.T("Song"), Track.Artist)
        : FromHistory ? WireText.T("Recent") : "";
    public string? ArtKey => Art.For(Track);
    public string Glyph => Track is not null ? "\uE8D6" : FromHistory ? "\uE81C" : "\uE721";
    public Visibility SubtitleVisibility => Subtitle.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    public override string ToString() => Text;
}
