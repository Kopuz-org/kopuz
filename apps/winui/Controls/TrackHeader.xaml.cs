using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Controls;

/// <summary>The column header over a track list; its columns fold away at the same widths the rows' do.</summary>
public sealed partial class TrackHeader : UserControl
{
    private TrackColumns _columns = TrackColumns.Library;

    public TrackHeader()
    {
        InitializeComponent();
        SizeChanged += (_, args) => Apply(args.NewSize.Width - 72);
        Loaded += (_, _) =>
        {
            Session.ConfigChanged += OnChanged;
            Session.FavoritesChanged += OnChanged;
            Apply(ActualWidth - 72);
        };
        Unloaded += (_, _) =>
        {
            Session.ConfigChanged -= OnChanged;
            Session.FavoritesChanged -= OnChanged;
        };
    }

    private void OnChanged() => Apply(ActualWidth - 72);

    /// <summary>Raised with "Title", "Artist", "Album" or "Duration" when a column header is clicked.</summary>
    public event Action<string>? SortRequested;

    public bool Sortable { get; set; } = true;

    public bool DurationSortable { get; set; } = true;

    internal void SetColumns(TrackColumns columns)
    {
        _columns = columns;
        Apply(ActualWidth - 72);
    }

    public void ShowSort(string? field, bool descending)
    {
        foreach (var (name, arrow) in new[] { ("Title", TitleArrow), ("Artist", ArtistArrow), ("Album", AlbumArrow), ("Duration", DurationArrow) })
        {
            arrow.Visibility = name == field ? Visibility.Visible : Visibility.Collapsed;
            arrow.Glyph = descending ? "\uE70D" : "\uE70E";
        }
    }

    private void Apply(double width)
    {
        if (width <= 0) return;
        var showArtist = _columns.Artist && width >= 560;
        var showAlbum = _columns.Album && width >= 760;
        ArtistColumn.Width = showArtist ? new GridLength(2, GridUnitType.Star) : new GridLength(0);
        AlbumColumn.Width = showAlbum ? new GridLength(2, GridUnitType.Star) : new GridLength(0);
        ArtistButton.Visibility = showArtist ? Visibility.Visible : Visibility.Collapsed;
        AlbumButton.Visibility = showAlbum ? Visibility.Visible : Visibility.Collapsed;
        CoverSpacer.Visibility = _columns.Cover && Session.Config?.ShowRowImages != false ? Visibility.Visible : Visibility.Collapsed;
        FavoriteSpacer.Visibility = Session.FavoritesKnown ? Visibility.Visible : Visibility.Collapsed;
        TitleButton.IsEnabled = ArtistButton.IsEnabled = AlbumButton.IsEnabled = Sortable;
        DurationButton.IsEnabled = Sortable && DurationSortable;
    }

    private void OnSort(object sender, RoutedEventArgs args)
    {
        if (sender is Button { Tag: string field }) SortRequested?.Invoke(field);
    }
}
