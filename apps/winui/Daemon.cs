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
    private readonly CancellationToken _lifetime;
    private readonly GrpcChannel _channel;
    private readonly V1.Kopuz.KopuzClient _client;

    private bool _connected;
    private string _status = "Connecting to kopuzd…";
    private bool _playing;
    private string _title = "Nothing playing";
    private string _artist = "";
    private bool _loaded;
    private string _commandError = "";
    private double _positionMs;
    private long _positionTime;
    internal ulong? PositionToken { get; private set; }
    private bool _positionPlaying;

    internal V1.Kopuz.KopuzClient Api => _client;
    internal PlayerState? State { get; private set; }
    internal event Action? CatalogChanged;
    internal event Action? QueueChanged;
    internal event Action? StateChanged;
    internal event Action? JobsChanged;
    internal event Action<NetworkStatus>? NetworkChanged;
    internal event Action<Notice>? Noticed;
    internal event Action? ConfigChanged;
    internal event Action? TrackChanged;
    internal event Action<JobProgress>? JobProgressed;
    internal event Action<JobFinished>? JobEnded;
    internal event Action<UpdateStatus>? UpdateChanged;
    public Daemon(DispatcherQueue ui)
    {
        _ui = ui;
        _lifetime = _stop.Token;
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
        _channel = GrpcChannel.ForAddress("http://localhost", new GrpcChannelOptions
        {
            HttpHandler = handler,
            DisposeHttpClient = true,
            MaxReceiveMessageSize = 64 * 1024 * 1024,
            MaxSendMessageSize = 32 * 1024 * 1024,
        });
        _client = new V1.Kopuz.KopuzClient(_channel);
    }

    public event PropertyChangedEventHandler? PropertyChanged;

    private static SecurityIdentifier? User { get; } = WindowsIdentity.GetCurrent().User;

    /// <summary>kopuzd's pipe for this user, as <c>proto::pipe::default_name</c> names it for this build's flavor, so a
    /// nightly build never reaches the stable daemon; <c>KOPUZ_SOCKET</c> picks another, normalized the same way as
    /// <c>proto::pipe::name</c>.</summary>
    public static string PipeName { get; } = Environment.GetEnvironmentVariable("KOPUZ_SOCKET") is { Length: > 0 } socket
        ? NormalizePipeName(socket)
        : $"{App.Channel}-{User?.Value}";

    private static string NormalizePipeName(string socket)
    {
        const string prefix = @"\\.\pipe\";
        if (socket.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
            return socket[prefix.Length..];
        return socket.Replace('\\', '-').Replace('/', '-').Replace(':', '-').TrimStart('-');
    }

    public bool Connected
    {
        get => _connected;
        private set
        {
            if (Set(ref _connected, value))
            {
                Changed(nameof(CanTransport));
            }
        }
    }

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

    public bool Loaded
    {
        get => _loaded;
        private set
        {
            if (Set(ref _loaded, value))
            {
                Changed(nameof(CanTransport));
            }
        }
    }
    public bool CanTransport => Connected && Loaded;
    public string CommandError { get => _commandError; private set => Set(ref _commandError, value); }

    public string Title { get => _title; private set => Set(ref _title, value); }

    public string Artist { get => _artist; private set => Set(ref _artist, value); }

    internal TrackInfo? Track { get; private set; }

    public string ToggleGlyph => Playing ? "\uE769" : "\uE768";

    public string ToggleLabel => Playing ? "Pause" : "Play";

    public void Start() => _ = FollowAsync(_lifetime);

    public void Toggle() => Send(token => _client.ToggleAsync(new ToggleRequest(), cancellationToken: token).ResponseAsync);

    public void Next() => Send(token => _client.NextAsync(new NextRequest(), cancellationToken: token).ResponseAsync);

    public void Previous() => Send(token => _client.PreviousAsync(new PreviousRequest(), cancellationToken: token).ResponseAsync);

    public void Pause() => Send(token => _client.PauseAsync(new PauseRequest(), cancellationToken: token).ResponseAsync);

    /// <summary>0.5 to 2; the pitch moves with it.</summary>
    internal void SetSpeed(float speed) => Send(token => _client.SetSpeedAsync(new V1.SetSpeed { Speed = speed }, cancellationToken: token).ResponseAsync);

    internal float Speed => State is { Speed: > 0 } state ? state.Speed : 1;

    internal void Seek(ulong milliseconds) => Send(token =>
        _client.SeekAsync(new Seek { PositionMs = milliseconds }, cancellationToken: token).ResponseAsync);

    /// <summary>A seek whose caller needs to know it landed; false when the daemon refused or could not be reached.</summary>
    internal async Task<bool> TrySeekAsync(ulong milliseconds, ulong? playbackToken = null, bool reportError = false)
    {
        var token = _lifetime;
        try
        {
            var request = new Seek { PositionMs = milliseconds };
            if (playbackToken is { } expected) request.ExpectedToken = expected;
            await _client.SeekAsync(request, cancellationToken: token).ResponseAsync;
            if (reportError) CommandError = "";
            return true;
        }
        catch (RpcException error) when (!token.IsCancellationRequested)
        {
            if (reportError && error.StatusCode is not (StatusCode.FailedPrecondition or StatusCode.Aborted))
                CommandError = error.Status.Detail;
            return false;
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
        {
            return false;
        }
    }

    internal void SetVolume(float volume) => Send(token =>
        _client.SetVolumeAsync(new SetVolume { Volume = volume }, cancellationToken: token).ResponseAsync);

    internal void SetMuted(bool muted) => Send(token =>
        _client.SetMutedAsync(new SetMuted { Muted = muted }, cancellationToken: token).ResponseAsync);

    internal void SetMode(SetMode mode) => Send(token =>
        _client.SetModeAsync(mode, cancellationToken: token).ResponseAsync);

    internal void Play(QueueContext context, uint index = 0) => ChangeQueue(context, QueueMode.Replace, index);

    /// <summary>Counts queue replacements, so a loader still feeding an older queue can tell it was replaced.</summary>
    internal int QueueGeneration { get; private set; }

    /// <summary>Reserves a generation before an asynchronous multi-page Play starts, superseding any earlier one.</summary>
    internal int ReserveQueueGeneration() => ++QueueGeneration;

    internal void ChangeQueue(QueueContext context, QueueMode mode, uint? index = null)
    {
        var request = new SetQueueRequest { Mode = mode, Context = context };
        if (index.HasValue) request.StartIndex = index.Value;
        if (mode == QueueMode.Replace) QueueGeneration++;
        Send(token => _client.SetQueueAsync(request, cancellationToken: token).ResponseAsync);
    }

    private const uint WireRevision = 3;
    private ulong? _stateRev;

    /// <summary><see cref="ChangeQueue"/> for a caller that needs to know whether the daemon took it and which generation it claimed.</summary>
    internal async Task<(bool Ok, StatusCode? Status, int Generation)> TryChangeQueueAsync(QueueContext context, QueueMode mode)
    {
        var generation = mode == QueueMode.Replace ? ++QueueGeneration : QueueGeneration;
        var token = _lifetime;
        try
        {
            await _client.SetQueueAsync(new SetQueueRequest { Mode = mode, Context = context }, cancellationToken: token).ResponseAsync;
            CommandError = "";
            return (true, null, generation);
        }
        catch (RpcException error) when (!token.IsCancellationRequested)
        {
            CommandError = error.Status.Detail;
            return (false, error.StatusCode, generation);
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
        {
            return (false, StatusCode.Cancelled, generation);
        }
    }

    internal void EditQueue(QueueEditRequest edit) => Send(token =>
        _client.EditQueueAsync(edit, cancellationToken: token).ResponseAsync);

    /// <summary><see cref="EditQueue"/> for a caller that needs to wait for confirmation before committing local positions.</summary>
    internal async Task<bool> TryEditQueueAsync(QueueEditRequest edit)
    {
        var token = _lifetime;
        try
        {
            await _client.EditQueueAsync(edit, cancellationToken: token).ResponseAsync;
            CommandError = "";
            return true;
        }
        catch (RpcException error) when (!token.IsCancellationRequested)
        {
            CommandError = error.Status.Detail;
            return false;
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
        {
            return false;
        }
    }

    internal async Task<bool> TrySetFavoriteAsync(string key, bool favorite)
    {
        var token = _lifetime;
        try
        {
            await _client.SetFavoriteAsync(new FavoriteRequest { Key = key, Favorite = favorite },
                cancellationToken: token).ResponseAsync;
            CommandError = "";
            return true;
        }
        catch (RpcException error) when (!token.IsCancellationRequested)
        {
            CommandError = error.Status.Detail;
            return false;
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
        {
            return false;
        }
    }

    internal ulong PositionMs
    {
        get
        {
            var speed = State is { Speed: > 0 } state ? state.Speed : 1;
            var elapsed = _positionPlaying ? Stopwatch.GetElapsedTime(_positionTime).TotalMilliseconds * speed : 0;
            return (ulong)(_positionMs + elapsed);
        }
    }

    public void Dispose()
    {
        _stop.Cancel();
        _channel.Dispose();
        _stop.Dispose();
    }

    // Shutdown can race a queued player update or the subscription's final disconnect.
    private void Dispatch(Action update)
    {
        if (_lifetime.IsCancellationRequested) return;
        _ui.TryEnqueue(() =>
        {
            if (!_lifetime.IsCancellationRequested) update();
            else WindowLog.Write("discarded queued daemon update during shutdown");
        });
    }

    private async Task FollowAsync(CancellationToken token)
    {
        var starts = 0;
        while (!token.IsCancellationRequested)
        {
            try
            {
                var status = await _client.GetStatusAsync(new GetStatusRequest(), cancellationToken: token);
                if (status.ProtoRevision != WireRevision)
                {
                    Report(false, $"kopuzd protocol revision {status.ProtoRevision} does not match this app ({WireRevision}).");
                    await Task.Delay(TimeSpan.FromSeconds(5), token);
                    continue;
                }
                Dispatch(() => _stateRev = null);
                Show(await _client.GetPlayerStateAsync(new GetPlayerStateRequest(), cancellationToken: token));
                Report(true, "");
                NotifyCatalogAndQueue();
                starts = 0;
                using var call = _client.Subscribe(new SubscribeRequest(), cancellationToken: token);
                await foreach (var envelope in call.ResponseStream.ReadAllAsync(token))
                {
                    await HandleAsync(envelope.Event, token);
                }
                Report(false, "kopuzd closed the connection");
            }
            catch (Exception error) when (token.IsCancellationRequested &&
                error is OperationCanceledException or RpcException or ObjectDisposedException)
            {
                return;
            }
            catch (RpcException error)
            {
                Report(false, error.Status.Detail);
                if (starts < StartTries && (error.StatusCode == StatusCode.Unavailable ||
                    error.Status.DebugException?.GetBaseException() is TimeoutException))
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
                NotifyCatalogAndQueue();
                break;
            case Event.KindOneofCase.Position:
                var position = update.Position;
                Dispatch(() =>
                {
                    if (PositionToken == position.Token)
                    {
                        SetPosition(position.PositionMs, position.Playing);
                    }
                });
                break;
            case Event.KindOneofCase.LibraryInvalidated:
            case Event.KindOneofCase.SourceStatus:
                Dispatch(() => CatalogChanged?.Invoke());
                break;
            case Event.KindOneofCase.QueueChanged:
                Dispatch(() => QueueChanged?.Invoke());
                break;
            case Event.KindOneofCase.JobProgress:
                var progress = update.JobProgress;
                Dispatch(() =>
                {
                    JobProgressed?.Invoke(progress);
                    JobsChanged?.Invoke();
                });
                break;
            case Event.KindOneofCase.JobFinished:
                var finished = update.JobFinished;
                Dispatch(() =>
                {
                    JobEnded?.Invoke(finished);
                    JobsChanged?.Invoke();
                });
                break;
            case Event.KindOneofCase.Update:
                var status = update.Update;
                Dispatch(() => UpdateChanged?.Invoke(status));
                break;
            case Event.KindOneofCase.Notice:
                var notice = update.Notice;
                Dispatch(() => Noticed?.Invoke(notice));
                break;
            case Event.KindOneofCase.ConfigChanged:
                Dispatch(() => ConfigChanged?.Invoke());
                break;
            case Event.KindOneofCase.NetworkStatus:
                var network = update.NetworkStatus;
                Dispatch(() => NetworkChanged?.Invoke(network));
                break;
        }
    }

    private void Show(PlayerState state)
    {
        var playing = state.Phase == Phase.Playing || state.Intent?.Loading is not null;
        var row = state.Fading?.Row ?? state.Row;
        Dispatch(() =>
        {
            if (_stateRev is { } seen && state.Rev < seen) return;
            _stateRev = state.Rev;
            State = state;
            PositionToken = state.Fading?.FromToken ?? state.Intent?.Committed?.Token ?? state.Intent?.Loading?.Token;
            var anchor = state.Position;
            var speed = state.Speed > 0 ? state.Speed : 1;
            var age = anchor is { Playing: true } && state.NowMs >= anchor.AtMs ? (state.NowMs - anchor.AtMs) * (double)speed : 0;
            SetPosition((anchor?.Ms ?? 0) + age, anchor?.Playing == true);
            Playing = playing;
            Loaded = row is not null;
            Title = row?.Title ?? "Nothing playing";
            Artist = row?.Artist ?? "";
            var changed = Track?.Key != row?.Key || !Equals(Track?.Artwork, row?.Artwork);
            Track = row;
            if (changed) TrackChanged?.Invoke();
            StateChanged?.Invoke();
        });
    }

    private void SetPosition(double milliseconds, bool playing)
    {
        _positionMs = milliseconds;
        _positionTime = Stopwatch.GetTimestamp();
        _positionPlaying = playing;
    }

    private void NotifyCatalogAndQueue() => Dispatch(() =>
    {
        CatalogChanged?.Invoke();
        QueueChanged?.Invoke();
    });

    private void Report(bool connected, string status)
    {
        Dispatch(() =>
        {
            Status = connected ? "" : "Waiting for kopuzd…";
            if (!connected)
            {
                _stateRev = null;
                Debug.WriteLine(status);
                _positionPlaying = false;
                if (Track is not null)
                {
                    Track = null;
                    TrackChanged?.Invoke();
                }
            }
            Connected = connected;
        });
    }

    private void Send<T>(Func<CancellationToken, Task<T>> command)
    {
        var token = _lifetime;
        if (token.IsCancellationRequested) return;
        _ = SendAsync();
        async Task SendAsync()
        {
            try
            {
                await command(token);
                Dispatch(() => CommandError = "");
            }
            catch (RpcException error) when (!token.IsCancellationRequested)
            {
                Dispatch(() => CommandError = error.Status.Detail);
            }
            catch (Exception error) when (token.IsCancellationRequested &&
                error is RpcException or OperationCanceledException or ObjectDisposedException)
            {
            }
        }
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
            using var _ = Process.Start(start);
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
