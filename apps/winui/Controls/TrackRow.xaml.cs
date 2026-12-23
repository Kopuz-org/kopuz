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
    private static readonly GridLength TwoStar = new(2, GridUnitType.Star);
    private static readonly GridLength ZeroLength = new(0);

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
    private bool _staticTooltipsApplied;
    private int _themeGeneration = -1;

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
            UpdateState(forceTheme: _themeGeneration != global::Kopuz.Theme.Generation);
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
        if (Item is null)
        {
            Art.SetKey(Cover, null);
            return;
        }
        Item.PropertyChanged += OnItemChanged;
        SetText(IndexText, Item.Number);
        SetText(TitleText, Item.Title);
        SetText(ArtistText, Item.Artist);
        SetText(SubtitleText, Item.Artist);
        SetText(AlbumText, Item.Album);
        SetText(DurationText, Item.Duration);
        var expVis = Item.Explicit ? Visibility.Visible : Visibility.Collapsed;
        if (ExplicitBadge.Visibility != expVis) ExplicitBadge.Visibility = expVis;
        var offVis = Item.Offline ? Visibility.Visible : Visibility.Collapsed;
        if (OfflineGlyph.Visibility != offVis) OfflineGlyph.Visibility = offVis;
        var albumEnabled = Item.Track.AlbumId.Length > 0;
        if (AlbumLink.IsEnabled != albumEnabled) AlbumLink.IsEnabled = albumEnabled;
        var artistEnabled = Item.HasArtistKey;
        if (ArtistLink.IsEnabled != artistEnabled) ArtistLink.IsEnabled = artistEnabled;
        ApplyWidth(ActualWidth);
        UpdateState();
    }

    private static void SetText(TextBlock block, string value)
    {
        if (!string.Equals(block.Text, value, StringComparison.Ordinal))
            block.Text = value;
    }

    private void OnItemChanged(object? sender, PropertyChangedEventArgs args)
    {
        if (args.PropertyName == nameof(TrackItem.Number) && Item is not null)
            SetText(IndexText, Item.Number);
        UpdateState();
    }

    private void ApplyWidth(double width)
    {
        if (Item is null) return;
        var columns = Item.Columns;
        var showCover = columns.Cover && Session.Config?.ShowRowImages != false;
        if (_showCover != showCover)
        {
            _showCover = showCover;
            CoverFrame.Visibility = showCover ? Visibility.Visible : Visibility.Collapsed;
        }
        var targetKey = showCover ? Item.ArtKey : null;
        if (Art.GetKey(Cover) != targetKey) Art.SetKey(Cover, targetKey);
        if (width <= 0) return;
        var showArtist = columns.Artist && width >= 560;
        var showAlbum = columns.Album && width >= 760;
        var showSubtitle = columns.Artist && !showArtist;

        if (_showArtist != showArtist)
        {
            _showArtist = showArtist;
            ArtistColumn.Width = showArtist ? TwoStar : ZeroLength;
            ArtistLink.Visibility = showArtist ? Visibility.Visible : Visibility.Collapsed;
        }
        if (_showAlbum != showAlbum)
        {
            _showAlbum = showAlbum;
            AlbumColumn.Width = showAlbum ? TwoStar : ZeroLength;
            AlbumLink.Visibility = showAlbum ? Visibility.Visible : Visibility.Collapsed;
        }
        if (_showSubtitle != showSubtitle)
        {
            _showSubtitle = showSubtitle;
            SubtitleText.Visibility = showSubtitle ? Visibility.Visible : Visibility.Collapsed;
        }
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
        if (_hover && PlayHover is null) FindName(nameof(PlayHover));
        var playHoverVisible = PlayHover?.Visibility == Visibility.Visible;
        var hoverOrPlayingChanged = playingChanged || _lastShowActions != showActions || _hover != playHoverVisible;

        if (hoverOrPlayingChanged)
        {
            PlayingGlyph.Visibility = playing && !_hover ? Visibility.Visible : Visibility.Collapsed;
            if (PlayHover is not null) PlayHover.Visibility = _hover ? Visibility.Visible : Visibility.Collapsed;
            IndexText.Visibility = !playing && !_hover ? Visibility.Visible : Visibility.Collapsed;
        }
        if (activeChanged || (PlayHover is not null && _lastActivePlaying is null))
        {
            _lastActivePlaying = activePlaying;
            if (PlayHover is not null)
            {
                PlayHoverGlyph.Glyph = activePlaying ? "\uE769" : "\uF5B0";
                var playLabel = WireText.T(activePlaying ? "Pause" : "Play");
                AutomationProperties.SetName(PlayHover, playLabel);
                if (_tooltipsApplied) ToolTipService.SetToolTip(PlayHover, playLabel);
            }
        }
        if (playingChanged || forceTheme || _themeGeneration != global::Kopuz.Theme.Generation)
        {
            _lastPlaying = playing;
            _themeGeneration = global::Kopuz.Theme.Generation;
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
            if (_tooltipsApplied) ToolTipService.SetToolTip(FavoriteButton, favoriteLabel);
        }
        if (_lastFavoritesKnown != favKnown)
        {
            _lastFavoritesKnown = favKnown;
            FavoriteButton.Visibility = favKnown ? Visibility.Visible : Visibility.Collapsed;
        }
        var targetFavOpacity = favorite || showActions ? 1 : 0;
        if (_lastShowActions != showActions || FavoriteButton.Opacity != targetFavOpacity)
        {
            _lastShowActions = showActions;
            FavoriteButton.Opacity = targetFavOpacity;
            MoreButton.Opacity = showActions ? 1 : 0;
        }
    }

    private void EnsureTooltips()
    {
        if (!_staticTooltipsApplied)
        {
            _staticTooltipsApplied = true;
            ToolTipService.SetToolTip(ExplicitBadge, WireText.T("Explicit"));
            ToolTipService.SetToolTip(OfflineGlyph, WireText.T("Downloaded"));
            ToolTipService.SetToolTip(MoreButton, WireText.T("More options"));
        }
        if (_tooltipsApplied || Item is null) return;
        _tooltipsApplied = true;
        ToolTipService.SetToolTip(TitleText, Item.Title);
        ToolTipService.SetToolTip(ArtistText, Item.Artist.Length > 0 ? Item.Artist : null);
        ToolTipService.SetToolTip(AlbumText, Item.Album.Length > 0 ? Item.Album : null);
        if (PlayHover is not null) ToolTipService.SetToolTip(PlayHover, WireText.T(_lastActivePlaying == true ? "Pause" : "Play"));
        ToolTipService.SetToolTip(FavoriteButton, WireText.T(_lastFavorite == true ? "Remove from favorites" : "Add to favorites"));
    }

    private void ActivateHover()
    {
        if (ScrollActivity.IsScrolling) return;
        _hover = true;
        if (PlayHover is null)
        {
            FindName(nameof(PlayHover));
            _lastActivePlaying = null;
        }
        UpdateState();
        EnsureTooltips();
    }

    private void OnPointerEntered(object sender, PointerRoutedEventArgs args) => ActivateHover();

    private void OnPointerMoved(object sender, PointerRoutedEventArgs args)
    {
        if (!_hover) ActivateHover();
    }

    private void OnPointerExited(object sender, PointerRoutedEventArgs args)
    {
        if (!_hover) return;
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
