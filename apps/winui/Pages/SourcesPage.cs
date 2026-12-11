using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Pages;

/// <summary>Where the music comes from: each source as a card with its state and commands, and adding new ones.</summary>
public sealed partial class SourcesPage : KopuzPage
{
    private readonly StackPanel _list = new() { Spacing = 8 };
    private readonly ContentPresenter _state = new();

    public SourcesPage()
    {
        var title = new TextBlock { Text = "Music sources", Style = (Style)Application.Current.Resources["PageTitle"] };
        var subtitle = new TextBlock
        {
            Text = "Kopuz plays from one source at a time: a folder on this PC, your own server, or a streaming service.",
            Style = (Style)Application.Current.Resources["Secondary"], TextWrapping = TextWrapping.Wrap,
        };
        var addFolder = Command("Add a music folder", "", () => _ = Actions.AddMusicFolderAsync(), accent: true);
        var addService = Command("Connect a service…", "", () => _ = AddSourceAsync());
        var commands = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Margin = new Thickness(0, 8, 0, 8), Children = { addFolder, addService } };
        Content = Column(new StackPanel
        {
            Spacing = 8, Padding = new Thickness(36, 28, 36, 40),
            Children = { title, subtitle, commands, _list, _state },
        });
    }

    public override string? Section => "Sources";

    private static Button Command(string label, string glyph, Action action, bool accent = false)
    {
        var button = new Button
        {
            Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { new FontIcon { Glyph = glyph, FontSize = 14 }, new TextBlock { Text = label } } },
        };
        if (accent) button.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
        button.Click += (_, _) => action();
        return button;
    }

    protected override void ShowDisconnected()
    {
        _list.Children.Clear();
        _state.Content = Disconnected();
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        var sources = await Session.Daemon.Api.GetSourcesAsync(new GetSourcesRequest(), cancellationToken: token);
        token.ThrowIfCancellationRequested();
        _list.Children.Clear();
        foreach (var source in sources.Sources.OrderByDescending(source => source.Active)) _list.Children.Add(Card(source));
        _state.Content = sources.Sources.Count == 0
            ? Message("", "No music sources yet", "Add a folder of music on this PC, or connect a service you use.")
            : null;
    }

    private UIElement Card(SourceInfo source)
    {
        var service = WireText.Render(source.Service?.Name);
        var avatar = new Grid { Width = 44, Height = 44, VerticalAlignment = VerticalAlignment.Center };
        avatar.Children.Add(new Border
        {
            CornerRadius = new CornerRadius(8), Background = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["CardBackgroundFillColorSecondaryBrush"],
            Child = new FontIcon { Glyph = source.Service?.Id == "folders" ? "" : "", FontSize = 20 },
        });
        var name = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        name.Children.Add(new TextBlock { Text = source.Name, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
        if (source.Active)
            name.Children.Add(new Border
            {
                CornerRadius = new CornerRadius(4), Padding = new Thickness(6, 1, 6, 2), VerticalAlignment = VerticalAlignment.Center,
                Background = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["AccentFillColorDefaultBrush"],
                Child = new TextBlock
                {
                    Text = "In use", FontSize = 11, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
                    Foreground = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["TextOnAccentFillColorPrimaryBrush"],
                },
            });
        var signIn = source.Authenticated ? source.Reauth : source.SignIn;
        var status = source.SignIn != SignInKind.None && !source.Authenticated && !source.Anonymous ? "Not signed in" : null;
        var detail = new TextBlock
        {
            Text = Format.Join(service, status, source.HasDetail ? source.Detail : null),
            Style = (Style)Application.Current.Resources["Secondary"], TextWrapping = TextWrapping.Wrap,
        };
        var report = new TextBlock { Visibility = Visibility.Collapsed, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 6, 0, 0) };
        var text = new StackPanel { Spacing = 2, VerticalAlignment = VerticalAlignment.Center, Children = { name, detail, report } };

        var commands = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, VerticalAlignment = VerticalAlignment.Center };
        if (!source.Active)
            commands.Children.Add(Command("Use", "", async () =>
            {
                if (await Session.Try(token => Session.Daemon.Api.SelectSourceAsync(new SourceId { Id = source.Id }, cancellationToken: token).ResponseAsync))
                {
                    Art.Clear();
                    await Session.RefreshAsync();
                    Reload();
                }
            }, accent: true));
        if (signIn is SignInKind.Password or SignInKind.Browser && !source.Authenticated)
            commands.Children.Add(Command("Sign in", "", () => _ = SignInAsync(source, signIn)));

        var more = new Button { Content = new FontIcon { Glyph = "", FontSize = 14 } };
        AutomationProperties(more, "More options");
        var menu = new MenuFlyout { Placement = Microsoft.UI.Xaml.Controls.Primitives.FlyoutPlacementMode.BottomEdgeAlignedRight };
        if (source.Settings.Count > 0) Actions.Add(menu, "Settings…", "", () => _ = ConfigureAsync(source));
        Actions.Add(menu, "Test connection", "", () => _ = TestAsync(source, report));
        if (source.Authenticated && signIn is SignInKind.Password or SignInKind.Browser)
            Actions.Add(menu, "Sign in again…", "", () => _ = SignInAsync(source, signIn));
        if (!source.Permanent)
        {
            Actions.Separate(menu);
            Actions.Add(menu, "Remove", "", () => _ = RemoveAsync(source));
        }
        more.Flyout = menu;
        commands.Children.Add(more);

        var grid = new Grid { ColumnSpacing = 16 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(text, 1);
        Grid.SetColumn(commands, 2);
        grid.Children.Add(avatar);
        grid.Children.Add(text);
        grid.Children.Add(commands);
        return new Border { Style = (Style)Application.Current.Resources["Card"], Child = grid };
    }

    private static void AutomationProperties(UIElement element, string name)
    {
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(element, name);
        ToolTipService.SetToolTip(element, name);
    }

    private async Task TestAsync(SourceInfo source, TextBlock report)
    {
        report.Visibility = Visibility.Visible;
        report.Text = "Testing the connection…";
        try
        {
            var result = await Session.Daemon.Api.TestSourceConnectionAsync(new SourceId { Id = source.Id }, cancellationToken: Session.Lifetime);
            report.Text = result.Checks.Count == 0 ? "Nothing to test for this source." :
                string.Join("\n", result.Checks.Select(check => $"{check.Step}: {check.Detail}"));
        }
        catch (RpcException error)
        {
            report.Text = error.Status.Detail;
        }
    }

    private async Task ConfigureAsync(SourceInfo source)
    {
        var form = new SchemaForm(source.Settings.Where(field => field.Kind?.Tag != FieldKindTag.Secret));
        if (await Dialogs.EditAsync($"{source.Name} settings", form.Body, async token =>
            {
                var values = new SetSourceSettingsRequest { Id = source.Id };
                values.Values.AddRange(form.Answers(secret: false, changesOnly: true));
                if (values.Values.Count > 0) await Session.Daemon.Api.SetSourceSettingsAsync(values, cancellationToken: token);
                return null;
            }))
        {
            await Session.RefreshAsync();
            Reload();
        }
    }

    private async Task SignInAsync(SourceInfo source, SignInKind signIn)
    {
        if (signIn == SignInKind.Browser)
        {
            Session.Notify("Finish signing in in your browser…");
            if (await Session.Try(token => Session.Daemon.Api.AuthenticateSourceAsync(new SourceId { Id = source.Id }, cancellationToken: token).ResponseAsync))
            {
                Session.Notify($"Signed in to {source.Name}", InfoBarSeverity.Success);
                await Session.RefreshAsync();
                Reload();
            }
            return;
        }
        var user = new TextBox { Header = "Username" };
        var password = new PasswordBox { Header = "Password" };
        var body = new StackPanel { Spacing = 12, MinWidth = 360, Children = { user, password } };
        if (await Dialogs.EditAsync($"Sign in to {source.Name}", body, async token =>
            {
                await Session.Daemon.Api.LoginSourceAsync(new SourceLoginRequest
                {
                    ServerId = source.Id, Username = user.Text, Password = password.Password,
                }, cancellationToken: token);
                return null;
            }, "Sign in"))
        {
            await Session.RefreshAsync();
            Reload();
        }
        password.Password = "";
    }

    private async Task RemoveAsync(SourceInfo source)
    {
        if (!await Dialogs.ConfirmAsync($"Remove {source.Name}?",
                "Kopuz forgets this source and its sign-in. Files on disk and on the server are not touched.", "Remove")) return;
        if (await Session.Try(token => Session.Daemon.Api.DeleteSourceAsync(new SourceId { Id = source.Id }, cancellationToken: token).ResponseAsync))
        {
            await Session.RefreshAsync();
            Reload();
        }
    }

    private async Task AddSourceAsync()
    {
        try
        {
            var services = await Session.Daemon.Api.GetServicesAsync(new GetServicesRequest(), cancellationToken: Session.Lifetime);
            var choices = services.Services.Select(service => new Choice<ServiceInfo>(WireText.Render(service.Name, service.Id), service)).ToArray();
            var list = new ListView
            {
                ItemsSource = choices, SelectionMode = ListViewSelectionMode.Single, SelectedIndex = choices.Length > 0 ? 0 : -1,
                MaxHeight = 360, MinWidth = 360,
            };
            var dialog = Dialogs.Create("Connect a service", list, "Continue");
            if (await dialog.ShowAsync() != ContentDialogResult.Primary || list.SelectedItem is not Choice<ServiceInfo> selected) return;
            var service = selected.Value;
            var name = new TextBox { Header = "Name", Text = selected.Label };
            var form = new SchemaForm(service.Fields);
            form.Body.Children.Insert(0, name);
            SourceInfo? created = null;
            if (!await Dialogs.EditAsync($"Connect {selected.Label}", form.Body, async token =>
                {
                    var draft = new SourceDraft { Name = name.Text.Trim(), Service = service.Id };
                    draft.Values.AddRange(form.Answers(secret: false));
                    draft.Secrets.AddRange(form.Answers(secret: true));
                    var check = await Session.Daemon.Api.CheckSourceDraftAsync(draft, cancellationToken: token);
                    if (check.Problems.Count > 0)
                        return string.Join("\n", check.Problems.Select(problem => WireText.Render(problem.Label, "Check the settings.")));
                    created = await Session.Daemon.Api.UpsertSourceAsync(draft, cancellationToken: token);
                    return null;
                }, "Connect")) return;
            if (created is { Authenticated: false, Anonymous: false } && created.SignIn is SignInKind.Browser or SignInKind.Password)
            {
                await SignInAsync(created, created.SignIn);
                var refreshed = await Session.Daemon.Api.GetSourcesAsync(new GetSourcesRequest(), cancellationToken: Session.Lifetime);
                created = refreshed.Sources.FirstOrDefault(source => source.Id == created.Id) ?? created;
            }
            if (created is { Active: false } &&
                await Dialogs.ConfirmAsync($"Use {created.Name} now?", "Kopuz will switch to it and show its music.", "Use it"))
                await Session.Daemon.Api.SelectSourceAsync(new SourceId { Id = created.Id }, cancellationToken: Session.Lifetime);
            await Session.RefreshAsync();
            Reload();
        }
        catch (RpcException error)
        {
            Session.Error(error);
        }
    }
}
