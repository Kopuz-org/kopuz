using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Controls;

/// <summary>Renders daemon plugin panels (Album / Artist / NowPlaying) and live integration panels.</summary>
internal static class PluginPanels
{
    public static async Task<int> PopulateAsync(Panel host, PanelPlace place, RenderPluginPanelRequest? template, CancellationToken token = default)
    {
        host.Children.Clear();
        if (template is null || !Session.Daemon.Connected) return 0;
        var cancel = token == default ? Session.Lifetime : token;
        try
        {
            var list = await Session.Daemon.Api.GetPluginPanelsAsync(new GetPluginPanelsRequest(), cancellationToken: cancel);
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
                    continue;
                }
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
                                Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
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
                            var pluginId = panel.Plugin;
                            var actionId = block.Action.Action;
                            btn.Click += async (_, _) =>
                            {
                                btn.IsEnabled = false;
                                try
                                {
                                    var answer = await Session.Daemon.Api.RunPluginActionAsync(
                                        new RunPluginActionRequest { Plugin = pluginId, Id = actionId },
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
            return 0;
        }
    }

    public static async Task PopulateIntegrationsAsync(Panel host, CancellationToken token)
    {
        if (!Session.Daemon.Connected) return;
        try
        {
            var list = await Session.Daemon.Api.GetIntegrationPanelsAsync(new GetIntegrationPanelsRequest(), cancellationToken: token);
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
                        panelBody.Children.Add(RenderIntegrationControl(panel.Id, section.Key, ctrl));
                    }
                }
                host.Children.Add(new Border
                {
                    Style = (Style)Application.Current.Resources["Card"],
                    Child = panelBody,
                });
            }
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException)
        {
        }
    }

    private static UIElement RenderIntegrationControl(string panelId, string sectionKey, PanelControl ctrl)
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
                Minimum = ctrl.Kind.Min,
                Maximum = ctrl.Kind.Max > ctrl.Kind.Min ? ctrl.Kind.Max : 100,
                Value = ctrl.Value,
                VerticalAlignment = VerticalAlignment.Center,
            },
            PanelControlTag.Button => MakeIntegrationButton(panelId, sectionKey, ctrl),
            PanelControlTag.Toggle => MakeIntegrationToggle(panelId, sectionKey, ctrl),
            PanelControlTag.Slider => MakeIntegrationSlider(panelId, sectionKey, ctrl),
            PanelControlTag.Choice => MakeIntegrationChoice(panelId, sectionKey, ctrl),
            _ => null,
        };
        if (input is not null)
        {
            Grid.SetColumn(input, 1);
            row.Children.Add(input);
        }
        return row;
    }

    private static Button MakeIntegrationButton(string panelId, string sectionKey, PanelControl ctrl)
    {
        var btn = new Button { Content = string.IsNullOrEmpty(ctrl.Text) ? ctrl.Label : ctrl.Text };
        btn.Click += async (_, _) =>
        {
            btn.IsEnabled = false;
            await Session.Try(t => Session.Daemon.Api.ActOnIntegrationAsync(
                new ActOnIntegrationRequest { Id = panelId, Section = sectionKey, Control = ctrl.Key }, cancellationToken: t).ResponseAsync);
            btn.IsEnabled = true;
        };
        return btn;
    }

    private static ToggleSwitch MakeIntegrationToggle(string panelId, string sectionKey, PanelControl ctrl)
    {
        var toggle = new ToggleSwitch { IsOn = ctrl.Value >= 0.5f, OnContent = "On", OffContent = "Off" };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(toggle, ctrl.Label);
        toggle.Toggled += (_, _) => _ = Session.Try(t => Session.Daemon.Api.ActOnIntegrationAsync(
            new ActOnIntegrationRequest { Id = panelId, Section = sectionKey, Control = ctrl.Key, Value = toggle.IsOn ? 1f : 0f }, cancellationToken: t).ResponseAsync);
        return toggle;
    }

    private static Slider MakeIntegrationSlider(string panelId, string sectionKey, PanelControl ctrl)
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
        return slider;
    }

    private static ComboBox MakeIntegrationChoice(string panelId, string sectionKey, PanelControl ctrl)
    {
        var box = new ComboBox { MinWidth = 160 };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(box, ctrl.Label);
        foreach (var opt in ctrl.Kind.Options)
            box.Items.Add(new ComboBoxItem { Content = WireText.Render(opt.Label, opt.Value), Tag = opt.Value });
        box.SelectedItem = box.Items.OfType<ComboBoxItem>().FirstOrDefault(i => (string)i.Tag == ctrl.Text);
        box.SelectionChanged += (_, _) =>
        {
            if (box.SelectedItem is ComboBoxItem { Tag: string value })
                _ = Session.Try(t => Session.Daemon.Api.ActOnIntegrationAsync(
                    new ActOnIntegrationRequest { Id = panelId, Section = sectionKey, Control = ctrl.Key, Text = value }, cancellationToken: t).ResponseAsync);
        };
        return box;
    }
}
