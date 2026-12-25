//! Lists the AirPlay receivers on the LAN, or plays a short quiet tone on one:
//!
//! ```text
//! cargo run -p kopuz-airplay --example tone                     # list
//! cargo run -p kopuz-airplay --example tone -- Bedroom          # tone, pause, resume, teardown
//! cargo run -p kopuz-airplay --example tone -- TV --pair        # show the PIN, read it, print credentials
//! cargo run -p kopuz-airplay --example tone -- TV --pair-start  # only ask the receiver to show its PIN
//! KOPUZ_AIRPLAY_CREDENTIALS=... cargo run -p kopuz-airplay --example tone -- TV
//! ```
//!
//! `RUST_LOG=airplay=trace` shows every timing request answered.
#![expect(
    clippy::print_stdout,
    reason = "a dev tool that reports to the terminal"
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use airplay::{AirPlaySink, Credentials, Device, Discovery, Pairing};
use player::engine::{AudioSink as _, CallbackOutput, DataCallbackFactory, NowPlaying, TargetLink};

const AMPLITUDE: f32 = 0.05;
const VOLUME: f32 = 0.2;

fn tone(frames: Arc<AtomicU64>) -> DataCallbackFactory {
    Box::new(move |config| {
        let rate = config.sample_rate as f32;
        let channels = config.channels;
        Box::new(move |data: &mut [f32]| {
            for frame in data.chunks_mut(channels) {
                let n = frames.fetch_add(1, Ordering::Relaxed) as f32;
                let sample = AMPLITUDE * (std::f32::consts::TAU * 440.0 * n / rate).sin();
                frame.fill(sample);
            }
            CallbackOutput {
                samples: data.len(),
                ..CallbackOutput::default()
            }
        })
    })
}

fn find(devices: &[Device], wanted: &str) -> Option<Device> {
    devices
        .iter()
        .find(|device| device.id.eq_ignore_ascii_case(wanted))
        .or_else(|| devices.iter().find(|device| device.name == wanted))
        .cloned()
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), String> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "airplay=debug".into()),
        )
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let discovery = Discovery::start()?;
    tokio::time::sleep(Duration::from_secs(4)).await;
    let devices = discovery.devices();
    for device in &devices {
        println!(
            "{:<20} {:<18} {:<20} {:<24} pin={}",
            device.name,
            device.id,
            device.model.as_deref().unwrap_or("-"),
            device.address,
            device.needs_pin
        );
    }
    let Some(wanted) = args.first() else {
        return Ok(());
    };
    let device = find(&devices, wanted).ok_or_else(|| format!("no receiver {wanted}"))?;

    if args.iter().any(|arg| arg == "--pair-start") {
        let _pairing = Pairing::start(&device).await?;
        println!(
            "{} accepted the pairing request and shows a PIN",
            device.name
        );
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--pair") {
        let pairing = Pairing::start(&device).await?;
        println!("PIN shown on {}: ", device.name);
        let mut pin = String::new();
        std::io::stdin()
            .read_line(&mut pin)
            .map_err(|error| error.to_string())?;
        let credentials = pairing.finish(&pin).await?;
        println!("KOPUZ_AIRPLAY_CREDENTIALS={credentials}");
        return Ok(());
    }

    let credentials: Option<Credentials> = std::env::var("KOPUZ_AIRPLAY_CREDENTIALS")
        .ok()
        .map(|text| text.parse())
        .transpose()?;
    let link = TargetLink::detached();
    let mut sink = AirPlaySink::connect(
        &device,
        credentials.as_ref(),
        link.clone(),
        format!("{}{}", airplay::PREFIX, device.id),
    )
    .await?;
    println!("connected to {}", device.name);
    sink.set_volume(VOLUME);
    let frames = Arc::new(AtomicU64::new(0));
    sink.open(None, tone(frames.clone()))?;
    sink.now_playing(&NowPlaying {
        title: "Test tone".into(),
        artist: "Kopuz".into(),
        album: "AirPlay".into(),
        artwork: None,
    });
    // The receiver plays 1.5 s behind, so 3 s sent is 1.5 s heard.
    tokio::time::sleep(Duration::from_millis(3000)).await;
    sink.pause();
    println!("paused after {} frames", frames.load(Ordering::Relaxed));
    tokio::time::sleep(Duration::from_millis(1000)).await;
    sink.play()?;
    println!("resumed");
    tokio::time::sleep(Duration::from_millis(3000)).await;
    println!(
        "lost: {}, frames taken: {}",
        link.is_lost(),
        frames.load(Ordering::Relaxed)
    );
    drop(sink);
    // Lets the teardown go out before the runtime stops.
    tokio::time::sleep(Duration::from_millis(500)).await;
    println!("torn down");
    Ok(())
}
