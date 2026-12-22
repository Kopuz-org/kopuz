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
    private bool? _showArtist;
    private bool? _showAlbum;
    private bool? _showSubtitle;
    private bool? _showCover;
    private bool? _lastPlaying;
    private bool? _lastActivePlaying;
    private bool? _lastFavorite;
    private bool? _lastFavoritesKnown;
    private bool? _lastShowActions;
    private bool _tooltipsApplied;

    public TrackRow()
    {
        InitializeComponent();
        DataContextChanged += OnDataContextChanged;
        SizeChanged += (_, args) => ApplyWidth(args.NewSize.Width);
        // Row images and theme palettes can change while a cached page keeps these rows.
        Loaded += (_, _) =>
        {
            Session.ConfigChanged += OnConfigChanged;
            Session.Daemon.StateChanged += OnDaemonStateChanged;
            global::Kopuz.Theme.Changed += OnThemeChanged;
            ApplyWidth(ActualWidth);
            UpdateState(forceTheme: true);
        };
        Unloaded += (_, _) =>
        {
            Session.ConfigChanged -= OnConfigChanged;
            Session.Daemon.StateChanged -= OnDaemonStateChanged;
            global::Kopuz.Theme.Changed -= OnThemeChanged;
        };
    }

    private void OnConfigChanged() => ApplyWidth(ActualWidth);

    private void OnDaemonStateChanged()
    {
        if (Item?.Playing == true || _lastPlaying == true) UpdateState();
    }

    private void OnThemeChanged() => UpdateState(forceTheme: true);

    public TrackItem? Item { get; private set; }

    private void OnDataContextChanged(FrameworkElement sender, DataContextChangedEventArgs args)
    {
        if (ReferenceEquals(Item, args.NewValue)) return;
        if (Item is not null) Item.PropertyChanged -= OnItemChanged;
        _hover = false;
        _focused = false;
        _tooltipsApplied = false;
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
        var showSubtitle = columns.Artist && !showArtist;
        var showCover = columns.Cover && Session.Config?.ShowRowImages != false;

        if (_showArtist != showArtist)
        {
            _showArtist = showArtist;
            ArtistColumn.Width = showArtist ? new GridLength(2, GridUnitType.Star) : new GridLength(0);
            ArtistLink.Visibility = showArtist ? Visibility.Visible : Visibility.Collapsed;
        }
        if (_showAlbum != showAlbum)
        {
            _showAlbum = showAlbum;
            AlbumColumn.Width = showAlbum ? new GridLength(2, GridUnitType.Star) : new GridLength(0);
            AlbumLink.Visibility = showAlbum ? Visibility.Visible : Visibility.Collapsed;
        }
        if (_showSubtitle != showSubtitle)
        {
            _showSubtitle = showSubtitle;
            SubtitleText.Visibility = showSubtitle ? Visibility.Visible : Visibility.Collapsed;
        }
        if (_showCover != showCover)
        {
            _showCover = showCover;
            CoverFrame.Visibility = showCover ? Visibility.Visible : Visibility.Collapsed;
        }
        var targetKey = showCover ? Item.ArtKey : null;
        if (Art.GetKey(Cover) != targetKey) Art.SetKey(Cover, targetKey);
    }

    private void UpdateState(bool forceTheme = false)
    {
        if (Item is null) return;
        var playing = Item.Playing;
        var activePlaying = playing && Session.Daemon.Playing;
        var favorite = Item.Favorite;
        var favKnown = Session.FavoritesKnown;
        var showActions = _hover || _focused;

        var playingChanged = _lastPlaying != playing;
        var activeChanged = _lastActivePlaying != activePlaying;
        var hoverOrPlayingChanged = playingChanged || _lastShowActions != showActions || _hover != (PlayHover.Visibility == Visibility.Visible);

        if (hoverOrPlayingChanged)
        {
            PlayingGlyph.Visibility = playing && !_hover ? Visibility.Visible : Visibility.Collapsed;
            PlayHover.Visibility = _hover ? Visibility.Visible : Visibility.Collapsed;
            IndexText.Visibility = !playing && !_hover ? Visibility.Visible : Visibility.Collapsed;
        }
        if (activeChanged)
        {
            _lastActivePlaying = activePlaying;
            PlayHoverGlyph.Glyph = activePlaying ? "\uE769" : "\uF5B0";
            var playLabel = WireText.T(activePlaying ? "Pause" : "Play");
            AutomationProperties.SetName(PlayHover, playLabel);
            ToolTipService.SetToolTip(PlayHover, playLabel);
        }
        if (playingChanged || forceTheme)
        {
            _lastPlaying = playing;
            TitleText.Foreground = playing
                ? global::Kopuz.Theme.Brush("AccentTextFillColorPrimaryBrush")
                : global::Kopuz.Theme.Brush("TextFillColorPrimaryBrush");
        }
        if (_lastFavorite != favorite)
        {
            _lastFavorite = favorite;
            FavoriteButton.IsChecked = favorite;
            FavoriteGlyph.Glyph = favorite ? "\uEB52" : "\uEB51";
            var favoriteLabel = WireText.T(favorite ? "Remove from favorites" : "Add to favorites");
            AutomationProperties.SetName(FavoriteButton, favoriteLabel);
            ToolTipService.SetToolTip(FavoriteButton, favoriteLabel);
        }
        if (_lastFavoritesKnown != favKnown)
        {
            _lastFavoritesKnown = favKnown;
            FavoriteButton.Visibility = favKnown ? Visibility.Visible : Visibility.Collapsed;
        }
        if (_lastShowActions != showActions || FavoriteButton.Opacity != (favorite || showActions ? 1 : 0))
        {
            _lastShowActions = showActions;
            FavoriteButton.Opacity = favorite || showActions ? 1 : 0;
            MoreButton.Opacity = showActions ? 1 : 0;
        }
    }

    private void EnsureTooltips()
    {
        if (_tooltipsApplied || Item is null) return;
        _tooltipsApplied = true;
        ToolTipService.SetToolTip(TitleText, Item.Title);
        ToolTipService.SetToolTip(ArtistText, Item.Artist.Length > 0 ? Item.Artist : null);
        ToolTipService.SetToolTip(AlbumText, Item.Album.Length > 0 ? Item.Album : null);
    }

    private void OnPointerEntered(object sender, PointerRoutedEventArgs args)
    {
        _hover = true;
        EnsureTooltips();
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
