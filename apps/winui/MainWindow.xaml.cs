using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

public sealed partial class MainWindow : Window
{
    public Daemon Daemon { get; }

    public MainWindow()
    {
        Daemon = new Daemon(DispatcherQueue);
        InitializeComponent();
        Closed += (_, _) => Daemon.Dispose();
        Daemon.Start();
    }

    private void OnNavigate(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        PageTitle.Text = args.IsSettingsSelected
            ? "Settings"
            : (args.SelectedItem as NavigationViewItem)?.Content as string ?? "Kopuz";
    }

    private void OnToggle(object sender, RoutedEventArgs e) => Daemon.Toggle();

    private void OnNext(object sender, RoutedEventArgs e) => Daemon.Next();

    private void OnPrevious(object sender, RoutedEventArgs e) => Daemon.Previous();
}
