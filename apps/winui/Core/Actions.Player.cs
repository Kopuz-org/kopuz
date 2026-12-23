using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

/// <summary>Playback speed, the sleep timer and star ratings: GPUI's transport overflow and rating menu.</summary>
internal static partial class Actions
{
    private static readonly float[] Speeds = [.5f, .75f, 1f, 1.25f, 1.5f, 2f];

    /// <summary>0.5× to 2×, the pitch moving with it.</summary>
    public static void AddSpeed(MenuFlyout menu)
    {
        var now = Session.Daemon.Speed;
        var sub = new MenuFlyoutSubItem
        {
            Text = Math.Abs(now - 1) < .01 ? WireText.T("Playback speed") : $"{WireText.T("Playback speed")} · {now:0.##}×",
            Icon = new FontIcon { Glyph = "\uEC4A" },
        };
        foreach (var speed in Speeds)
        {
            var value = speed;
            var item = new RadioMenuFlyoutItem
            {
                Text = value == 1 ? WireText.T("Normal") : $"{value:0.##}×",
                GroupName = "speed",
                IsChecked = Math.Abs(now - value) < .01,
            };
            item.Click += (_, _) => Session.Daemon.SetSpeed(value);
            sub.Items.Add(item);
        }
        menu.Items.Add(sub);
    }

    public static void PopulateSpeedMenu(MenuFlyout menu)
    {
        menu.Items.Clear();
        var now = Session.Daemon.Speed;
        foreach (var speed in Speeds)
        {
            var value = speed;
            var item = new RadioMenuFlyoutItem
            {
                Text = value == 1 ? WireText.T("Normal") : $"{value:0.##}×",
                GroupName = "speed",
                IsChecked = Math.Abs(now - value) < .01,
            };
            item.Click += (_, _) => Session.Daemon.SetSpeed(value);
            menu.Items.Add(item);
        }
    }

    public static void AddSleepTimer(MenuFlyout menu)
    {
        var sub = new MenuFlyoutSubItem { Text = SleepTimer.Label, Icon = new FontIcon { Glyph = "\uE708" } };
        PopulateSleepItems(sub.Items);
        menu.Items.Add(sub);
    }

    public static void PopulateSleepTimerMenu(MenuFlyout menu)
    {
        menu.Items.Clear();
        PopulateSleepItems(menu.Items);
    }

    private static void PopulateSleepItems(IList<MenuFlyoutItemBase> target)
    {
        var off = new RadioMenuFlyoutItem { Text = WireText.T("Off"), GroupName = "sleep", IsChecked = !SleepTimer.Armed };
        off.Click += (_, _) => SleepTimer.Cancel();
        target.Add(off);
        foreach (var minutes in SleepTimer.Minutes)
        {
            var m = minutes;
            var item = new RadioMenuFlyoutItem
            {
                Text = WireText.F("{ $count } minutes", m.ToString()),
                GroupName = "sleep",
                IsChecked = SleepTimer.SelectedMinutes == m,
            };
            item.Click += (_, _) => SleepTimer.After(m);
            target.Add(item);
        }
        var end = new RadioMenuFlyoutItem { Text = WireText.T("End of song"), GroupName = "sleep", IsChecked = SleepTimer.EndOfTrack };
        end.Click += (_, _) => SleepTimer.AtEndOfTrack();
        target.Add(end);
    }

    /// <summary>Your own 1 to 5 stars for a song, kept by kopuzd whatever the source.</summary>
    public static void AddRating(MenuFlyout menu, string key)
    {
        if (!Session.Capabilities.Ratings) return;
        var sub = new MenuFlyoutSubItem { Icon = new FontIcon { Glyph = "\uE734" } };
        var items = new List<(uint Value, RadioMenuFlyoutItem Item)>();
        for (uint stars = 0; stars <= 5; stars++)
        {
            var value = stars;
            var item = new RadioMenuFlyoutItem
            {
                Text = value == 0 ? WireText.T("No rating") : new string('★', (int)value) + new string('☆', 5 - (int)value),
                GroupName = "stars",
            };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(item, value == 0
                ? WireText.T("No rating") : WireText.F("{ $count } of 5 stars", value.ToString()));
            item.Click += (_, _) => _ = Session.RateAsync(key, value);
            sub.Items.Add(item);
            items.Add((value, item));
        }
        void Update()
        {
            var now = Session.Rating(key);
            sub.Text = !Session.RatingsKnown ? WireText.T("Rate · loading…") : now > 0 ? $"{WireText.T("Rating")} · {new string('★', (int)now)}" : WireText.T("Rate");
            foreach (var (value, item) in items) item.IsChecked = Session.RatingsKnown && now == value;
        }
        Update();
        void OnRating(string changed) { if (changed == key) Update(); }
        void OnLoaded() => Update();
        Session.RatingChanged += OnRating;
        Session.RatingsLoaded += OnLoaded;
        menu.Closed += OnClosed;
        void OnClosed(object? sender, object args)
        {
            menu.Closed -= OnClosed;
            Session.RatingChanged -= OnRating;
            Session.RatingsLoaded -= OnLoaded;
        }
        menu.Items.Add(sub);
    }
}
