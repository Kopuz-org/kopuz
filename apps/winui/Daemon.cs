using System.ComponentModel;
using System.Diagnostics;
using System.IO.Pipes;
using System.Runtime.CompilerServices;
using System.Security.Principal;
using Grpc.Core;
using Grpc.Net.Client;
using Kopuz.V1;
using Microsoft.UI.Dispatching;

namespace Kopuz;

/// <summary>
/// The one connection to kopuzd: dials its named pipe, starts it when nothing answers, and follows
/// the event stream. Views bind to its properties and send every command through it.
/// </summary>
public sealed class Daemon : INotifyPropertyChanged, IDisposable
{
    private const int StartTries = 3;

    private readonly DispatcherQueue _ui;
    private readonly CancellationTokenSource _stop = new();
    private readonly GrpcChannel _channel;
    private readonly V1.Kopuz.KopuzClient _client;

    private bool _connected;
    private string _status = "Connecting to kopuzd…";
    private bool _playing;
    private string _title = "Nothing playing";
    private string _artist = "";
    private bool _loaded;

    public Daemon(DispatcherQueue ui)
    {
        _ui = ui;
        var handler = new SocketsHttpHandler
        {
            ConnectCallback = async (_, token) =>
            {
                var pipe = new NamedPipeClientStream(".", PipeName, PipeDirection.InOut, PipeOptions.Asynchronous);
                try
                {
                    await pipe.ConnectAsync(2000, token).ConfigureAwait(false);
                    var owner = pipe.GetAccessControl().GetOwner(typeof(SecurityIdentifier));
                    if (!Equals(owner, User))
                    {
                        throw new UnauthorizedAccessException($"{PipeName} is not owned by this user");
                    }
                    return pipe;
                }
                catch
                {
                    await pipe.DisposeAsync().ConfigureAwait(false);
                    throw;
                }
            },
        };
        _channel = GrpcChannel.ForAddress("http://localhost", new GrpcChannelOptions { HttpHandler = handler });
        _client = new V1.Kopuz.KopuzClient(_channel);
    }

    public event PropertyChangedEventHandler? PropertyChanged;

    private static SecurityIdentifier? User { get; } = WindowsIdentity.GetCurrent().User;

    /// <summary>kopuzd's pipe for this user, as <c>proto::pipe::default_name</c> names it for the stable flavor.</summary>
    public static string PipeName { get; } = $"kopuz-{User?.Value}";

    public bool Connected { get => _connected; private set => Set(ref _connected, value); }

    public string Status { get => _status; private set => Set(ref _status, value); }

    public bool Playing
    {
        get => _playing;
        private set
        {
            if (Set(ref _playing, value))
            {
                Changed(nameof(ToggleGlyph));
                Changed(nameof(ToggleLabel));
            }
        }
    }

    public bool Loaded { get => _loaded; private set => Set(ref _loaded, value); }

    public string Title { get => _title; private set => Set(ref _title, value); }

    public string Artist { get => _artist; private set => Set(ref _artist, value); }

    public string ToggleGlyph => Playing ? "\uE769" : "\uE768";

    public string ToggleLabel => Playing ? "Pause" : "Play";

    public void Start() => _ = FollowAsync(_stop.Token);

    public void Toggle() => Send(token => _client.ToggleAsync(new ToggleRequest(), cancellationToken: token).ResponseAsync);

    public void Next() => Send(token => _client.NextAsync(new NextRequest(), cancellationToken: token).ResponseAsync);

    public void Previous() => Send(token => _client.PreviousAsync(new PreviousRequest(), cancellationToken: token).ResponseAsync);

    public void Dispose()
    {
        _stop.Cancel();
        _channel.Dispose();
        _stop.Dispose();
    }

    private async Task FollowAsync(CancellationToken token)
    {
        var starts = 0;
        while (!token.IsCancellationRequested)
        {
            try
            {
                Show(await _client.GetPlayerStateAsync(new GetPlayerStateRequest(), cancellationToken: token));
                Report(true, "");
                starts = 0;
                using var call = _client.Subscribe(new SubscribeRequest(), cancellationToken: token);
                await foreach (var envelope in call.ResponseStream.ReadAllAsync(token))
                {
                    await HandleAsync(envelope.Event, token);
                }
                Report(false, "kopuzd closed the connection");
            }
            catch (OperationCanceledException) when (token.IsCancellationRequested)
            {
                return;
            }
            catch (RpcException error)
            {
                Report(false, error.Status.Detail);
                if (error.StatusCode == StatusCode.Unavailable && starts < StartTries)
                {
                    starts++;
                    StartDaemon();
                }
            }
            try
            {
                await Task.Delay(TimeSpan.FromSeconds(2), token);
            }
            catch (OperationCanceledException)
            {
                return;
            }
        }
    }

    private async Task HandleAsync(Event? update, CancellationToken token)
    {
        switch (update?.KindCase)
        {
            case Event.KindOneofCase.PlayerState:
                Show(update.PlayerState);
                break;
            case Event.KindOneofCase.Resync:
                Show(await _client.GetPlayerStateAsync(new GetPlayerStateRequest(), cancellationToken: token));
                break;
        }
    }

    private void Show(PlayerState state)
    {
        var playing = state.Phase == Phase.Playing;
        var row = state.Row;
        _ui.TryEnqueue(() =>
        {
            Playing = playing;
            Loaded = row is not null;
            Title = row?.Title ?? "Nothing playing";
            Artist = row?.Artist ?? "";
        });
    }

    private void Report(bool connected, string status)
    {
        _ui.TryEnqueue(() =>
        {
            Connected = connected;
            Status = connected ? "" : status;
        });
    }

    private void Send(Func<CancellationToken, Task<MutationResult>> command)
    {
        _ = Task.Run(async () =>
        {
            try
            {
                await command(_stop.Token);
            }
            catch (RpcException error)
            {
                Report(Connected, error.Status.Detail);
            }
        });
    }

    /// <summary><c>KOPUZD</c>, else a kopuzd.exe beside this app, else the one on <c>PATH</c>, the way <c>client::launch</c> looks.</summary>
    private static void StartDaemon()
    {
        var beside = Path.Combine(AppContext.BaseDirectory, "kopuzd.exe");
        var program = Environment.GetEnvironmentVariable("KOPUZD") is { Length: > 0 } set
            ? set
            : File.Exists(beside) ? beside : "kopuzd.exe";
        var start = new ProcessStartInfo(program)
        {
            CreateNoWindow = true,
            UseShellExecute = false,
        };
        start.ArgumentList.Add("--socket");
        start.ArgumentList.Add($@"\\.\pipe\{PipeName}");
        start.ArgumentList.Add("--exit-with-app");
        try
        {
            Process.Start(start);
        }
        catch (Exception error) when (error is System.ComponentModel.Win32Exception or FileNotFoundException)
        {
            Debug.WriteLine($"could not start kopuzd: {error.Message}");
        }
    }

    private bool Set<T>(ref T field, T value, [CallerMemberName] string name = "")
    {
        if (EqualityComparer<T>.Default.Equals(field, value))
        {
            return false;
        }
        field = value;
        Changed(name);
        return true;
    }

    private void Changed(string name) => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));
}
