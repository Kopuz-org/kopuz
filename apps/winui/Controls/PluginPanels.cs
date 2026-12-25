using System.Runtime.CompilerServices;
using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Controls;

/// <summary>Renders daemon plugin panels (Album / Artist / NowPlaying), live integration panels, and quick player controls.</summary>
internal static class PluginPanels
{
    /// <summary>The load that currently owns each host; an older load stops touching the host once a newer one starts.</summary>
    private static readonly ConditionalWeakTable<Panel, object> Owners = new();

    /// <summary>What <see cref="PopulateAsync"/> returns when a newer load took the host over.</summary>
    public const int Superseded = -1;

    /// <summary>What <see cref="PopulateQuickControlsAsync"/> returns when loading failed with an RPC error.</summary>
    public const int Failed = -2;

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
                body.Children.Add(UiText.Skip(new TextBlock
                {
                    Text = panel.Title,
                    Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
                }));
                foreach (var block in blocks.Blocks)
                {
                    switch (block.KindCase)
                    {
                        case PanelBlock.KindOneofCase.Heading:
                            body.Children.Add(UiText.Skip(new TextBlock
                            {
                                Text = block.Heading,
                                Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
                                Margin = new Thickness(0, 4, 0, 0),
                            }));
                            break;
                        case PanelBlock.KindOneofCase.Text:
                            body.Children.Add(UiText.Skip(new TextBlock
                            {
                                Text = block.Text,
                                TextWrapping = TextWrapping.Wrap,
                                Foreground = secondary,
                            }));
                            break;
                        case PanelBlock.KindOneofCase.Tracks when block.Tracks.Keys.Count > 0:
                            var keys = block.Tracks.Keys.ToList();
                            var play = new Button
                            {
                                Content = $"{WireText.T("Play")} · {Format.Count(keys.Count, "song")}",
                            };
                            play.Click += (_, _) =>
                            {
                                var ctx = new QueueContext { Tracks = new QueueContext.Types.TrackKeys() };
                                ctx.Tracks.Keys.AddRange(keys);
                                Session.Daemon.Play(ctx);
                            };
                            body.Children.Add(play);
                            await AppendResolvedTracksAsync(body, keys, secondary, cancel);
                            if (!Current()) return Superseded;
                            break;
                        case PanelBlock.KindOneofCase.Action:
                            var btn = new Button { Content = block.Action.Label };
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
                                    // Re-render panel in case the action changed its content.
                                    if (Current() && !cancel.IsCancellationRequested)
                                        _ = PopulateAsync(host, place, template, token);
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

    private static async Task AppendResolvedTracksAsync(StackPanel body, List<string> keys, Microsoft.UI.Xaml.Media.Brush secondary, CancellationToken token)
    {
        try
        {
            var req = new TracksByKeysRequest();
            req.Keys.AddRange(keys.Take(12));
            var resolved = await Session.Daemon.Api.GetTracksByKeysAsync(req, cancellationToken: token);
            if (token.IsCancellationRequested || resolved.Items.Count == 0) return;
            var allKeys = new QueueContext.Types.TrackKeys();
            allKeys.Keys.AddRange(keys);
            var keyPositions = new Dictionary<string, Queue<int>>(StringComparer.Ordinal);
            for (var k = 0; k < keys.Count; k++)
            {
                if (!keyPositions.TryGetValue(keys[k], out var queue))
                {
                    queue = new Queue<int>();
                    keyPositions[keys[k]] = queue;
                }
                queue.Enqueue(k);
            }
            for (var i = 0; i < resolved.Items.Count; i++)
            {
                var track = resolved.Items[i];
                var idx = keyPositions.TryGetValue(track.Key, out var positions) && positions.Count > 0
                    ? (uint)positions.Dequeue()
                    : (uint)Math.Max(0, keys.IndexOf(track.Key));
                var row = new Button
                {
                    Style = (Style)Application.Current.Resources["SubtleButton"],
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                    HorizontalContentAlignment = HorizontalAlignment.Left,
                    Padding = new Thickness(8, 6, 8, 6),
                    Content = new StackPanel
                    {
                        Spacing = 1,
                        Children =
                        {
                            UiText.Skip(new TextBlock { Text = track.Title, TextTrimming = TextTrimming.CharacterEllipsis }),
                            UiText.Skip(new TextBlock
                            {
                                Text = Format.Join(track.Artist, track.HasDurationMs && track.DurationMs > 0 ? Format.Duration(track.DurationMs) : null),
                                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                                Foreground = secondary,
                                TextTrimming = TextTrimming.CharacterEllipsis,
                            }),
                        },
                    },
                };
                row.Click += (_, _) => Session.Daemon.Play(new QueueContext { Tracks = allKeys }, idx);
                body.Children.Add(row);
            }
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException)
        {
        }
    }

    public static async Task<bool> HasQuickControlsAsync(CancellationToken token)
    {
        if (!Session.Daemon.Connected) return false;
        try
        {
            var list = await Session.Daemon.Api.GetIntegrationPanelsAsync(new GetIntegrationPanelsRequest(), cancellationToken: token);
            return list.Panels.Any(p => p.Sections.Any(s => s.Controls.Any(c => c.Quick)));
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException)
        {
            return false;
        }
    }

    /// <summary>Populates quick integration controls (`PanelControl.Quick`) inside the PlayerBar popover.</summary>
    public static async Task<int> PopulateQuickControlsAsync(Panel host, CancellationToken token)
    {
        var owner = new object();
        Owners.AddOrUpdate(host, owner);
        bool Current() => Owners.TryGetValue(host, out var now) && ReferenceEquals(now, owner);
        host.Children.Clear();
        if (!Session.Daemon.Connected) return 0;
        try
        {
            var list = await Session.Daemon.Api.GetIntegrationPanelsAsync(new GetIntegrationPanelsRequest(), cancellationToken: token);
            if (token.IsCancellationRequested || !Current()) return Superseded;
            var count = 0;
            void Refresh()
            {
                if (!token.IsCancellationRequested && Current())
                    _ = PopulateQuickControlsAsync(host, token);
            }
            foreach (var panel in list.Panels)
            {
                var quicks = panel.Sections
                    .SelectMany(s => s.Controls.Where(c => c.Quick).Select(c => (Section: s.Key, Control: c)))
                    .ToList();
                if (quicks.Count == 0) continue;
                host.Children.Add(UiText.Skip(new TextBlock
                {
                    Text = WireText.Render(panel.Name, panel.Id),
                    Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
                }));
                foreach (var (sectionKey, ctrl) in quicks)
                {
                    host.Children.Add(RenderIntegrationControl(host, panel.Id, sectionKey, ctrl, Refresh));
                    count++;
                }
            }
            if (count == 0)
                host.Children.Add(new TextBlock
                {
                    Text = WireText.T("No quick controls available."),
                    Style = (Style)Application.Current.Resources["Secondary"],
                });
            return count;
        }
        catch (OperationCanceledException)
        {
            return Superseded;
        }
        catch (RpcException error)
        {
            if (token.IsCancellationRequested || !Current()) return Superseded;
            host.Children.Add(new TextBlock
            {
                Text = Session.DescribeError(error),
                Style = (Style)Application.Current.Resources["Secondary"],
                TextWrapping = TextWrapping.Wrap,
            });
            return Failed;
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
            while (!token.IsCancellationRequested)
            {
                await Task.Delay(TimeSpan.FromSeconds(2), token);
                // Re-rendering under the pointer or keyboard would drop a drag or an open list.
                if (host.XamlRoot is not { } root || HasFocusWithin(host, root)) continue;
                await RenderIntegrationsAsync(host, token, respectFocus: true);
            }
        }
        catch (OperationCanceledException)
        {
        }
    }

    private static readonly ConditionalWeakTable<Panel, HashSet<ComboBox>> OpenPickers = new();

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
            void Refresh() => _ = RenderIntegrationsAsync(host, token);
            var cards = new List<UIElement>();
            foreach (var panel in list.Panels)
            {
                var panelBody = new StackPanel { Spacing = 10 };
                panelBody.Children.Add(UiText.Skip(new TextBlock
                {
                    Text = WireText.Render(panel.Name, panel.Id),
                    Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"],
                }));
                foreach (var section in panel.Sections)
                {
                    if (section.Title.Length > 0)
                    {
                        panelBody.Children.Add(UiText.Skip(new TextBlock
                        {
                            Text = section.Title,
                            Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
                            Margin = new Thickness(0, 4, 0, 0),
                        }));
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
        catch (RpcException error) when (!token.IsCancellationRequested)
        {
            if (host.Children.Count == 0)
            {
                var retry = new Button { Content = WireText.T("Try again") };
                retry.Click += (_, _) => _ = RenderIntegrationsAsync(host, token);
                host.Children.Add(new Border
                {
                    Style = (Style)Application.Current.Resources["Card"],
                    Child = new StackPanel
                    {
                        Spacing = 8,
                        Children =
                        {
                            new TextBlock { Text = Session.DescribeError(error), TextWrapping = TextWrapping.Wrap, Style = (Style)Application.Current.Resources["Secondary"] },
                            retry,
                        },
                    },
                });
                Changed?.Invoke(host);
            }
        }
        catch (OperationCanceledException)
        {
        }
    }

    private static UIElement RenderIntegrationControl(Panel host, string panelId, string sectionKey, PanelControl ctrl, Action refresh)
    {
        var row = new Grid { ColumnSpacing = 12 };
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.Children.Add(UiText.Skip(new TextBlock { Text = ctrl.Label, VerticalAlignment = VerticalAlignment.Center, TextWrapping = TextWrapping.Wrap }));

        FrameworkElement? input = ctrl.Kind?.Tag switch
        {
            PanelControlTag.Status => UiText.Skip(new TextBlock
            {
                Text = ctrl.Text,
                Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
                VerticalAlignment = VerticalAlignment.Center,
            }),
            PanelControlTag.Meter => MakeIntegrationMeter(ctrl),
            PanelControlTag.Button => MakeIntegrationButton(panelId, sectionKey, ctrl, refresh),
            PanelControlTag.Toggle => MakeIntegrationToggle(panelId, sectionKey, ctrl, refresh),
            PanelControlTag.Slider => MakeIntegrationSlider(host, panelId, sectionKey, ctrl, refresh),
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

    private static FrameworkElement MakeIntegrationMeter(PanelControl ctrl)
    {
        var bar = new ProgressBar
        {
            Width = 140,
            Minimum = 0,
            Maximum = 1,
            Value = Math.Clamp(ctrl.Value, 0, 1),
            VerticalAlignment = VerticalAlignment.Center,
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(bar, ctrl.Label);
        var label = UiText.Skip(new TextBlock
        {
            Text = string.IsNullOrEmpty(ctrl.Text) ? $"{ctrl.Value * 100:0}%" : ctrl.Text,
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
            Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
            VerticalAlignment = VerticalAlignment.Center,
            MinWidth = 40,
            TextAlignment = TextAlignment.Right,
        });
        return new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { bar, label } };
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
        var toggle = new ToggleSwitch { IsOn = ctrl.Value >= 0.5f, OnContent = WireText.T("On"), OffContent = WireText.T("Off"), MinWidth = 0 };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(toggle, ctrl.Label);
        var reverting = false;
        toggle.Toggled += async (_, _) =>
        {
            if (reverting) return;
            var wanted = toggle.IsOn;
            toggle.IsEnabled = false;
            var ok = await Session.Try(t => Session.Daemon.Api.ActOnIntegrationAsync(
                new ActOnIntegrationRequest { Id = panelId, Section = sectionKey, Control = ctrl.Key, Value = wanted ? 1f : 0f }, cancellationToken: t).ResponseAsync);
            toggle.IsEnabled = true;
            if (ok) refresh();
            else
            {
                reverting = true;
                toggle.IsOn = !wanted;
                reverting = false;
            }
        };
        return toggle;
    }

    private static FrameworkElement MakeIntegrationSlider(Panel host, string panelId, string sectionKey, PanelControl ctrl, Action refresh)
    {
        var min = ctrl.Kind.Min;
        var max = ctrl.Kind.Max > ctrl.Kind.Min ? ctrl.Kind.Max : 100f;
        var step = ctrl.Kind.Step > 0 ? ctrl.Kind.Step : (max - min <= 2 ? 0.05 : 1);
        var slider = new Slider
        {
            Width = 160,
            Minimum = min,
            Maximum = max,
            StepFrequency = step,
            Value = Math.Clamp(ctrl.Value, min, max),
        };
        var readout = UiText.Skip(new TextBlock
        {
            Text = string.IsNullOrEmpty(ctrl.Text) ? FormatSliderValue(slider.Value, step) : ctrl.Text,
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
            Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
            VerticalAlignment = VerticalAlignment.Center,
            MinWidth = 44,
            TextAlignment = TextAlignment.Right,
        });
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(slider, ctrl.Label);

        var pending = false;
        var timer = host.DispatcherQueue.CreateTimer();
        timer.Interval = TimeSpan.FromMilliseconds(140);
        timer.IsRepeating = false;
        async Task FlushAsync()
        {
            if (!pending) return;
            pending = false;
            timer.Stop();
            var value = (float)slider.Value;
            await Session.Try(t => Session.Daemon.Api.ActOnIntegrationAsync(
                new ActOnIntegrationRequest { Id = panelId, Section = sectionKey, Control = ctrl.Key, Value = value }, cancellationToken: t).ResponseAsync);
        }
        timer.Tick += async (_, _) => await FlushAsync();
        slider.Unloaded += (_, _) => timer.Stop();
        slider.ValueChanged += (_, args) =>
        {
            readout.Text = FormatSliderValue(args.NewValue, step);
            pending = true;
            timer.Stop();
            timer.Start();
        };
        slider.LostFocus += async (_, _) =>
        {
            await FlushAsync();
            refresh();
        };
        return new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { readout, slider } };
    }

    private static string FormatSliderValue(double value, double step) =>
        step < 1 ? $"{value:0.##}" : $"{value:0}";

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
        var previous = box.Items.OfType<ComboBoxItem>().FirstOrDefault(i => (string)i.Tag == ctrl.Text);
        box.SelectedItem = previous;
        var reverting = false;
        box.SelectionChanged += async (_, _) =>
        {
            if (reverting || box.SelectedItem is not ComboBoxItem { Tag: string value } selected) return;
            var ok = await Session.Try(t => Session.Daemon.Api.ActOnIntegrationAsync(
                new ActOnIntegrationRequest { Id = panelId, Section = sectionKey, Control = ctrl.Key, Text = value }, cancellationToken: t).ResponseAsync);
            if (ok)
            {
                previous = selected;
                refresh();
            }
            else
            {
                reverting = true;
                box.SelectedItem = previous;
                reverting = false;
            }
        };
        return box;
    }
}
