using System.ComponentModel;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Kopuz.Controls;

/// <summary>A song in a list: number or playing glyph, cover, title, artist, album, favorite, length, more.</summary>
public sealed partial class TrackRow : UserControl
{
    private bool _hover;
    private bool _focused;

    public TrackRow()
    {
        InitializeComponent();
        DataContextChanged += OnDataContextChanged;
        SizeChanged += (_, args) => ApplyWidth(args.NewSize.Width);
        // Row images and theme palettes can change while a cached page keeps these rows.
        Loaded += (_, _) =>
        {
            Session.ConfigChanged += OnConfigChanged;
            Session.Daemon.StateChanged += UpdateState;
            global::Kopuz.Theme.Changed += UpdateState;
            ApplyWidth(ActualWidth);
            UpdateState();
        };
        Unloaded += (_, _) =>
        {
            Session.ConfigChanged -= OnConfigChanged;
            Session.Daemon.StateChanged -= UpdateState;
            global::Kopuz.Theme.Changed -= UpdateState;
        };
    }

    private void OnConfigChanged() => ApplyWidth(ActualWidth);

    public TrackItem? Item { get; private set; }

    private void OnDataContextChanged(FrameworkElement sender, DataContextChangedEventArgs args)
    {
        if (ReferenceEquals(Item, args.NewValue)) return;
        if (Item is not null) Item.PropertyChanged -= OnItemChanged;
        _hover = false;
        _focused = false;
        Item = args.NewValue as TrackItem;
        if (Item is not null) Item.PropertyChanged += OnItemChanged;
        Bindings.Update();
        if (Item is null)
        {
            Art.SetKey(Cover, null);
            return;
        }
        ExplicitBadge.Visibility = Item.Explicit ? Visibility.Visible : Visibility.Collapsed;
        OfflineGlyph.Visibility = Item.Offline ? Visibility.Visible : Visibility.Collapsed;
        AlbumLink.IsEnabled = Item.Track.AlbumId.Length > 0;
        ArtistLink.IsEnabled = Item.Track.Credits.Any(credit => credit.HasKey);
        ToolTipService.SetToolTip(TitleText, Item.Title);
        ToolTipService.SetToolTip(ArtistText, Item.Artist.Length > 0 ? Item.Artist : null);
        ToolTipService.SetToolTip(AlbumText, Item.Album.Length > 0 ? Item.Album : null);
        ApplyWidth(ActualWidth);
        UpdateState();
    }

    private void OnItemChanged(object? sender, PropertyChangedEventArgs args)
    {
        if (args.PropertyName == nameof(TrackItem.Number)) IndexText.Text = Item?.Number ?? "";
        UpdateState();
    }

    private void ApplyWidth(double width)
    {
        if (Item is null || width <= 0) return;
        var columns = Item.Columns;
        var showArtist = columns.Artist && width >= 560;
        var showAlbum = columns.Album && width >= 760;
        ArtistColumn.Width = showArtist ? new GridLength(2, GridUnitType.Star) : new GridLength(0);
        AlbumColumn.Width = showAlbum ? new GridLength(2, GridUnitType.Star) : new GridLength(0);
        ArtistLink.Visibility = showArtist ? Visibility.Visible : Visibility.Collapsed;
        AlbumLink.Visibility = showAlbum ? Visibility.Visible : Visibility.Collapsed;
        SubtitleText.Visibility = columns.Artist && !showArtist ? Visibility.Visible : Visibility.Collapsed;
        var cover = columns.Cover && Session.Config?.ShowRowImages != false;
        CoverFrame.Visibility = cover ? Visibility.Visible : Visibility.Collapsed;
        // Set with the visibility, so a retained row shown again after row images come back on gets its cover.
        Art.SetKey(Cover, cover ? Item.ArtKey : null);
    }

    private void UpdateState()
    {
        if (Item is null) return;
        var playing = Item.Playing;
        var activePlaying = playing && Session.Daemon.Playing;
        PlayingGlyph.Visibility = playing && !_hover ? Visibility.Visible : Visibility.Collapsed;
        PlayHover.Visibility = _hover ? Visibility.Visible : Visibility.Collapsed;
        PlayHoverGlyph.Glyph = activePlaying ? "\uE769" : "\uF5B0";
        var playLabel = WireText.T(activePlaying ? "Pause" : "Play");
        AutomationProperties.SetName(PlayHover, playLabel);
        ToolTipService.SetToolTip(PlayHover, playLabel);
        IndexText.Visibility = !playing && !_hover ? Visibility.Visible : Visibility.Collapsed;
        TitleText.Foreground = playing
            ? global::Kopuz.Theme.Brush("AccentTextFillColorPrimaryBrush")
            : global::Kopuz.Theme.Brush("TextFillColorPrimaryBrush");
        var favorite = Item.Favorite;
        FavoriteButton.IsChecked = favorite;
        FavoriteGlyph.Glyph = favorite ? "\uEB52" : "\uEB51";
        FavoriteButton.Visibility = Session.FavoritesKnown ? Visibility.Visible : Visibility.Collapsed;
        var showActions = _hover || _focused;
        FavoriteButton.Opacity = favorite || showActions ? 1 : 0;
        MoreButton.Opacity = showActions ? 1 : 0;
        var favoriteLabel = WireText.T(favorite ? "Remove from favorites" : "Add to favorites");
        AutomationProperties.SetName(FavoriteButton, favoriteLabel);
        ToolTipService.SetToolTip(FavoriteButton, favoriteLabel);
    }

    private void OnPointerEntered(object sender, PointerRoutedEventArgs args)
    {
        _hover = true;
        UpdateState();
    }

    private void OnPointerExited(object sender, PointerRoutedEventArgs args)
    {
        _hover = false;
        UpdateState();
    }

    private void OnActionFocus(object sender, RoutedEventArgs args)
    {
        _focused = true;
        UpdateState();
    }

    private void OnActionBlur(object sender, RoutedEventArgs args)
    {
        _focused = false;
        UpdateState();
    }

    private void OnPlay(object sender, RoutedEventArgs args)
    {
        if (Item is null) return;
        if (Item.Playing && Session.Daemon.CanTransport) Session.Daemon.Toggle();
        else Item.Owner.Play(Item);
    }

    private void OnDoubleTapped(object sender, DoubleTappedRoutedEventArgs args)
    {
        if (Item is null || args.OriginalSource is DependencyObject source && IsInButton(source)) return;
        Item.Owner.Play(Item);
        args.Handled = true;
    }

    private bool IsInButton(DependencyObject element)
    {
        for (var node = element; node is not null && !ReferenceEquals(node, this); node = VisualTreeHelper.GetParent(node))
        {
            if (node is ButtonBase) return true;
        }
        return false;
    }

    private void OnFavorite(object sender, RoutedEventArgs args)
    {
        if (Item is null) return;
        var favorite = !Item.Favorite;
        Item.Favorite = favorite;
        Session.SetFavorite(Item.Key, favorite);
    }

    private void OnMore(object sender, RoutedEventArgs args)
    {
        if (Item is null) return;
        Actions.Show(MenuFor(Item), MoreButton);
    }

    private void OnContextRequested(UIElement sender, ContextRequestedEventArgs args)
    {
        if (Item is null) return;
        var menu = MenuFor(Item);
        Actions.Show(menu, Root, args.TryGetPosition(Root, out var point) ? point : null);
        args.Handled = true;
    }

    /// <summary>The selection's menu when this row is part of a multi-row selection, else this row's.</summary>
    private MenuFlyout MenuFor(TrackItem item)
    {
        if (FindList() is { SelectedItems.Count: > 1 } list && list.SelectedItems.Contains(item))
            return Actions.SelectionMenu(list.SelectedItems.OfType<TrackItem>().OrderBy(row => row.Index).ToList());
        return Actions.TrackMenu(item);
    }

    private ListViewBase? FindList()
    {
        for (DependencyObject? node = this; node is not null; node = VisualTreeHelper.GetParent(node))
        {
            if (node is ListViewBase list) return list;
        }
        return null;
    }

    private void OnArtist(object sender, RoutedEventArgs args)
    {
        if (Item?.Track.Credits.FirstOrDefault(credit => credit.HasKey) is { } credit)
            Session.Navigate(typeof(Pages.ArtistPage), new ArtistInfo { Key = credit.Key, Name = credit.Name });
    }

    private void OnAlbum(object sender, RoutedEventArgs args)
    {
        if (Item?.Track.AlbumId is { Length: > 0 } album)
            Session.Navigate(typeof(Pages.DetailPage), new Detail.Album(album));
    }
}
