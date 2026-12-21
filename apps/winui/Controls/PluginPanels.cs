using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Controls;

/// <summary>Renders daemon plugin panels (Album / Artist / NowPlaying) and live integration panels.</summary>
internal static class PluginPanels
{
    /// <summary>The load that currently owns each host; an older load stops touching the host once a newer one starts.</summary>
    private static readonly System.Runtime.CompilerServices.ConditionalWeakTable<Panel, object> Owners = new();

    /// <summary>What <see cref="PopulateAsync"/> returns when a newer load took the host over.</summary>
    public const int Superseded = -1;

    public static event Action<Panel>? Changed;

    /// <summary>Secondary text on the Now Playing host, which is always dark whatever the app theme.</summary>
    private static readonly Microsoft.UI.Xaml.Media.SolidColorBrush DarkSecondary = new(Windows.UI.Color.FromArgb(200, 255, 255, 255));

    private static RunPluginActionRequest ActionRequest(string plugin, string action, RenderPluginPanelRequest template)
    {
        var request = new RunPluginActionRequest { Plugin = plugin, Id = action };
        switch (template.TargetCase)
        {
            case RenderPluginPanelRequest.TargetOneofCase.AlbumId:
                request.AlbumId = template.AlbumId;
                break;
            case RenderPluginPanelRequest.TargetOneofCase.ArtistKey:
                request.ArtistKey = template.ArtistKey;
                break;
            case RenderPluginPanelRequest.TargetOneofCase.TrackKey:
                request.TrackKeys.Add(template.TrackKey);
                break;
        }
        return request;
    }

    public static async Task<int> PopulateAsync(Panel host, PanelPlace place, RenderPluginPanelRequest? template, CancellationToken token = default)
    {
        var owner = new object();
        Owners.AddOrUpdate(host, owner);
        bool Current() => Owners.TryGetValue(host, out var now) && ReferenceEquals(now, owner);
        host.Children.Clear();
        if (template is null || !Session.Daemon.Connected) return 0;
        var cancel = token == default ? Session.Lifetime : token;
        var secondary = place == PanelPlace.NowPlaying ? DarkSecondary : global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush");
        try
        {
            var list = await Session.Daemon.Api.GetPluginPanelsAsync(new GetPluginPanelsRequest(), cancellationToken: cancel);
            if (!Current()) return Superseded;
            var matching = list.Panels.Where(p => p.Places.Contains(place)).ToList();
            var rendered = 0;
            foreach (var panel in matching)
            {
                var req = template.Clone();
                req.Plugin = panel.Plugin;
                req.Id = panel.Id;
                PanelBlockList blocks;
                try
                {
                    blocks = await Session.Daemon.Api.RenderPluginPanelAsync(req, cancellationToken: cancel);
                }
                catch (RpcException)
                {
                    if (!Current()) return Superseded;
                    continue;
                }
                if (!Current()) return Superseded;
                if (blocks.Blocks.Count == 0) continue;

                var body = new StackPanel { Spacing = 8 };
                body.Children.Add(new TextBlock
                {
                    Text = panel.Title,
                    Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
                });
                foreach (var block in blocks.Blocks)
                {
                    switch (block.KindCase)
                    {
                        case PanelBlock.KindOneofCase.Heading:
                            body.Children.Add(new TextBlock
                            {
                                Text = block.Heading,
                                Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
                                Margin = new Thickness(0, 4, 0, 0),
                            });
                            break;
                        case PanelBlock.KindOneofCase.Text:
                            body.Children.Add(new TextBlock
                            {
                                Text = block.Text,
                                TextWrapping = TextWrapping.Wrap,
                                Foreground = secondary,
                            });
                            break;
                        case PanelBlock.KindOneofCase.Tracks when block.Tracks.Keys.Count > 0:
                            var play = new Button
                            {
                                Content = $"Play {Format.Count(block.Tracks.Keys.Count, "song")}",
                            };
                            var keys = block.Tracks.Keys.ToList();
                            play.Click += (_, _) =>
                            {
                                var ctx = new QueueContext { Tracks = new QueueContext.Types.TrackKeys() };
                                ctx.Tracks.Keys.AddRange(keys);
                                Session.Daemon.Play(ctx);
                            };
                            body.Children.Add(play);
                            break;
                        case PanelBlock.KindOneofCase.Action:
                            var btn = new Button { Content = block.Action.Label };
                            // The action runs on what the panel shows; without a target the daemon takes it for a palette action.
                            var action = ActionRequest(panel.Plugin, block.Action.Action, template);
                            btn.Click += async (_, _) =>
                            {
                                btn.IsEnabled = false;
                                try
                                {
                                    var answer = await Session.Daemon.Api.RunPluginActionAsync(
                                        action.Clone(),
                                        cancellationToken: Session.Lifetime);
                                    if (!string.IsNullOrEmpty(answer.Message))
                                        Session.Notify(answer.Message);
                                }
                                catch (RpcException error)
                                {
                                    Session.Error(error);
                                }
                                finally
                                {
                                    btn.IsEnabled = true;
                                }
                            };
                            body.Children.Add(btn);
                            break;
                    }
                }
                host.Children.Add(new Border
                {
                    Style = (Style)Application.Current.Resources["Card"],
                    Child = body,
                });
                rendered++;
            }
            return rendered;
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException)
        {
            return Current() ? 0 : Superseded;
        }
    }

    /// <summary>Fills <paramref name="host"/> with the live integration panels and keeps them current for the visit
    /// <paramref name="token"/> spans: after each action, and on a timer while nothing in them has focus.</summary>
    public static async Task PopulateIntegrationsAsync(Panel host, CancellationToken token, Action? changed = null)
    {
        if (changed is not null)
        {
            void OnChanged(Panel panel) { if (ReferenceEquals(panel, host)) changed(); }
            Changed += OnChanged;
            token.Register(() => Changed -= OnChanged);
        }
        await RenderIntegrationsAsync(host, token);
        changed?.Invoke();
        _ = KeepFreshAsync(host, token);
    }

    private static async Task KeepFreshAsync(Panel host, CancellationToken token)
    {
        try
        {
            while (true)
            {
                await Task.Delay(TimeSpan.FromSeconds(10), token);
                // Re-rendering under the pointer or keyboard would drop a drag or an open list.
                if (host.XamlRoot is not { } root || HasFocusWithin(host, root)) continue;
                await RenderIntegrationsAsync(host, token, respectFocus: true);
            }
        }
        catch (OperationCanceledException)
        {
        }
    }

    private static readonly System.Runtime.CompilerServices.ConditionalWeakTable<Panel, HashSet<ComboBox>> OpenPickers = new();

    private static bool HasFocusWithin(Panel host, XamlRoot root)
    {
        if (OpenPickers.TryGetValue(host, out var open) && open.Count > 0) return true;
        for (var node = Microsoft.UI.Xaml.Input.FocusManager.GetFocusedElement(root) as DependencyObject; node is not null;
             node = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(node))
            if (ReferenceEquals(node, host)) return true;
        return false;
    }

    private static async Task RenderIntegrationsAsync(Panel host, CancellationToken token, bool respectFocus = false)
    {
        if (!Session.Daemon.Connected) return;
        var owner = new object();
        Owners.AddOrUpdate(host, owner);
        try
        {
            var list = await Session.Daemon.Api.GetIntegrationPanelsAsync(new GetIntegrationPanelsRequest(), cancellationToken: token);
            if (token.IsCancellationRequested || !Owners.TryGetValue(host, out var now) || !ReferenceEquals(now, owner)) return;
            if (respectFocus && host.XamlRoot is { } root && HasFocusWithin(host, root)) return;
            // ActOnIntegration returns no panel, so an action re-reads them all.
            void Refresh() => _ = RenderIntegrationsAsync(host, token);
            var cards = new List<UIElement>();
            foreach (var panel in list.Panels)
            {
                var panelBody = new StackPanel { Spacing = 10 };
                panelBody.Children.Add(new TextBlock
                {
                    Text = WireText.Render(panel.Name, panel.Id),
                    Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"],
                });
                foreach (var section in panel.Sections)
                {
                    if (section.Title.Length > 0)
                    {
                        panelBody.Children.Add(new TextBlock
                        {
                            Text = section.Title,
                            Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
                            Margin = new Thickness(0, 4, 0, 0),
                        });
                    }
                    foreach (var ctrl in section.Controls)
                    {
                        panelBody.Children.Add(RenderIntegrationControl(host, panel.Id, section.Key, ctrl, Refresh));
                    }
                }
                cards.Add(new Border
                {
                    Style = (Style)Application.Current.Resources["Card"],
                    Child = panelBody,
                });
            }
            host.Children.Clear();
            foreach (var card in cards) host.Children.Add(card);
            Changed?.Invoke(host);
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException)
        {
        }
    }

    private static UIElement RenderIntegrationControl(Panel host, string panelId, string sectionKey, PanelControl ctrl, Action refresh)
    {
        var row = new Grid { ColumnSpacing = 12 };
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.Children.Add(new TextBlock { Text = ctrl.Label, VerticalAlignment = VerticalAlignment.Center });

        FrameworkElement? input = ctrl.Kind?.Tag switch
        {
            PanelControlTag.Status => new TextBlock
            {
                Text = ctrl.Text,
                Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
                VerticalAlignment = VerticalAlignment.Center,
            },
            PanelControlTag.Meter => new ProgressBar
            {
                Width = 160,
                Minimum = 0,
                Maximum = 1,
                Value = ctrl.Value,
                VerticalAlignment = VerticalAlignment.Center,
            },
            PanelControlTag.Button => MakeIntegrationButton(panelId, sectionKey, ctrl, refresh),
            PanelControlTag.Toggle => MakeIntegrationToggle(panelId, sectionKey, ctrl, refresh),
            PanelControlTag.Slider => MakeIntegrationSlider(panelId, sectionKey, ctrl, refresh),
            PanelControlTag.Choice => MakeIntegrationChoice(host, panelId, sectionKey, ctrl, refresh),
            _ => null,
        };
        if (input is not null)
        {
            Grid.SetColumn(input, 1);
            row.Children.Add(input);
        }
        return row;
    }

    private static Button MakeIntegrationButton(string panelId, string sectionKey, PanelControl ctrl, Action refresh)
    {
        var btn = new Button { Content = string.IsNullOrEmpty(ctrl.Text) ? ctrl.Label : ctrl.Text };
        btn.Click += async (_, _) =>
        {
            btn.IsEnabled = false;
            if (await Session.Try(t => Session.Daemon.Api.ActOnIntegrationAsync(
                new ActOnIntegrationRequest { Id = panelId, Section = sectionKey, Control = ctrl.Key }, cancellationToken: t).ResponseAsync))
                refresh();
            btn.IsEnabled = true;
        };
        return btn;
    }

    private static ToggleSwitch MakeIntegrationToggle(string panelId, string sectionKey, PanelControl ctrl, Action refresh)
    {
        var toggle = new ToggleSwitch { IsOn = ctrl.Value >= 0.5f, OnContent = "On", OffContent = "Off" };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(toggle, ctrl.Label);
        toggle.Toggled += async (_, _) =>
        {
            await Session.Try(t => Session.Daemon.Api.ActOnIntegrationAsync(
                new ActOnIntegrationRequest { Id = panelId, Section = sectionKey, Control = ctrl.Key, Value = toggle.IsOn ? 1f : 0f }, cancellationToken: t).ResponseAsync);
            refresh();
        };
        return toggle;
    }

    private static Slider MakeIntegrationSlider(string panelId, string sectionKey, PanelControl ctrl, Action refresh)
    {
        var slider = new Slider
        {
            Width = 180,
            Minimum = ctrl.Kind.Min,
            Maximum = ctrl.Kind.Max > ctrl.Kind.Min ? ctrl.Kind.Max : 100,
            StepFrequency = ctrl.Kind.Step > 0 ? ctrl.Kind.Step : 1,
            Value = ctrl.Value,
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(slider, ctrl.Label);
        slider.ValueChanged += (_, args) => _ = Session.Try(t => Session.Daemon.Api.ActOnIntegrationAsync(
            new ActOnIntegrationRequest { Id = panelId, Section = sectionKey, Control = ctrl.Key, Value = (float)args.NewValue }, cancellationToken: t).ResponseAsync);
        // Refreshing on every step would rebuild the slider under the drag, so wait until it is let go.
        slider.LostFocus += (_, _) => refresh();
        return slider;
    }

    private static ComboBox MakeIntegrationChoice(Panel host, string panelId, string sectionKey, PanelControl ctrl, Action refresh)
    {
        var box = new ComboBox { MinWidth = 160 };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(box, ctrl.Label);
        var open = OpenPickers.GetOrCreateValue(host);
        box.DropDownOpened += (_, _) => open.Add(box);
        box.DropDownClosed += (_, _) => open.Remove(box);
        box.Unloaded += (_, _) => open.Remove(box);
        foreach (var opt in ctrl.Kind.Options)
            box.Items.Add(new ComboBoxItem { Content = WireText.Render(opt.Label, opt.Value), Tag = opt.Value });
        box.SelectedItem = box.Items.OfType<ComboBoxItem>().FirstOrDefault(i => (string)i.Tag == ctrl.Text);
        box.SelectionChanged += async (_, _) =>
        {
            if (box.SelectedItem is not ComboBoxItem { Tag: string value }) return;
            await Session.Try(t => Session.Daemon.Api.ActOnIntegrationAsync(
                new ActOnIntegrationRequest { Id = panelId, Section = sectionKey, Control = ctrl.Key, Text = value }, cancellationToken: t).ResponseAsync);
            refresh();
        };
        return box;
    }
}
