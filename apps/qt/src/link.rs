use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use futures_util::Stream;
use hyper_util::rt::TokioIo;
use prost_reflect::{
    DescriptorPool, DeserializeOptions, DynamicMessage, MessageDescriptor, MethodDescriptor,
    SerializeOptions, ServiceDescriptor,
};
use tonic::Status;
use tonic::codec::{Codec, DecodeBuf, Decoder, EncodeBuf, Encoder};
use tonic::transport::{Channel, Endpoint, Uri};
use tower::service_fn;

const SERVICE: &str = "kopuz.v1.Kopuz";
const MAX_DECODING_MESSAGE_SIZE: usize = 40 * 1024 * 1024;

pub struct Link {
    pub runtime: tokio::runtime::Runtime,
    pub address: client::Address,
    pub managed: bool,
    channel: Channel,
    service: ServiceDescriptor,
}

pub struct Failure {
    pub code: i32,
    pub message: String,
}

impl From<Status> for Failure {
    fn from(status: Status) -> Self {
        Self {
            code: status.code() as i32,
            message: status.message().to_owned(),
        }
    }
}

impl Failure {
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self {
            code: tonic::Code::InvalidArgument as i32,
            message: message.into(),
        }
    }

    pub fn json(&self) -> String {
        serde_json::json!({ "code": self.code, "message": self.message }).to_string()
    }
}

pub fn socket() -> Option<PathBuf> {
    std::env::var_os("KOPUZ_SOCKET")
        .map(PathBuf::from)
        .or_else(client::default_socket_path)
}

pub fn link() -> Option<&'static Link> {
    endpoint().ok()
}

pub fn endpoint() -> Result<&'static Link, &'static str> {
    static LINK: OnceLock<Result<Link, String>> = OnceLock::new();
    LINK.get_or_init(|| {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .map_err(|error| error.to_string())?;
        let _context = runtime.enter();
        let pool = DescriptorPool::decode(proto::FILE_DESCRIPTOR_SET)
            .map_err(|error| error.to_string())?;
        let service = pool
            .get_service_by_name(SERVICE)
            .ok_or_else(|| SERVICE.to_owned())?;
        let (channel, address, managed) = if let Ok(host) = std::env::var("KOPUZ_DAEMON_ADDR") {
            let endpoint = Endpoint::from_shared(format!("http://{host}"))
                .map_err(|error| error.to_string())?
                .http2_keep_alive_interval(Duration::from_secs(30))
                .keep_alive_timeout(Duration::from_secs(10))
                .keep_alive_while_idle(true);
            (endpoint.connect_lazy(), client::Address::Tcp(host), false)
        } else {
            let path = socket().ok_or_else(|| i18n::t("daemon_unreachable"))?;
            let managed = std::env::var_os("KOPUZ_SOCKET").is_none();
            (
                channel(path.clone()),
                client::Address::Socket(path),
                managed,
            )
        };
        drop(_context);
        Ok(Link {
            channel,
            runtime,
            address,
            managed,
            service,
        })
    })
    .as_ref()
    .map_err(String::as_str)
}

fn channel(path: PathBuf) -> Channel {
    Endpoint::from_static("http://localhost").connect_with_connector_lazy(service_fn(
        move |_: Uri| {
            let path = path.clone();
            async move { dial(path).await.map(TokioIo::new) }
        },
    ))
}

#[cfg(unix)]
async fn dial(path: PathBuf) -> std::io::Result<tokio::net::UnixStream> {
    tokio::net::UnixStream::connect(path).await
}

#[cfg(windows)]
async fn dial(path: PathBuf) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    proto::pipe::connect(&path).await
}

impl Link {
    fn method(&self, name: &str) -> Result<MethodDescriptor, Failure> {
        self.service
            .methods()
            .find(|method| method.name() == name)
            .ok_or_else(|| Failure::invalid(i18n::t_with("qt_method", &[("method", name.into())])))
    }

    fn request(method: &MethodDescriptor, json: &str) -> Result<DynamicMessage, Failure> {
        let body = if json.trim().is_empty() { "{}" } else { json };
        let mut deserializer = serde_json::Deserializer::from_str(body);
        let options =
            DeserializeOptions::new().deny_unknown_fields(cfg!(any(debug_assertions, test)));
        let message =
            DynamicMessage::deserialize_with_options(method.input(), &mut deserializer, &options)
                .map_err(|error| Failure::invalid(format!("{}: {error}", method.name())))?;
        deserializer
            .end()
            .map_err(|error| Failure::invalid(format!("{}: {error}", method.name())))?;
        Ok(message)
    }

    fn path(method: &MethodDescriptor) -> Result<http::uri::PathAndQuery, Failure> {
        http::uri::PathAndQuery::try_from(format!("/{SERVICE}/{}", method.name()))
            .map_err(|error| Failure::invalid(error.to_string()))
    }

    async fn ready(&self) -> Result<tonic::client::Grpc<Channel>, Failure> {
        let mut grpc = tonic::client::Grpc::new(self.channel.clone())
            .max_decoding_message_size(MAX_DECODING_MESSAGE_SIZE);
        grpc.ready().await.map_err(|error| Failure {
            code: tonic::Code::Unavailable as i32,
            message: error.to_string(),
        })?;
        Ok(grpc)
    }

    pub fn kopuz_client(&self) -> proto::kopuz_client::KopuzClient<Channel> {
        proto::kopuz_client::KopuzClient::new(self.channel.clone())
            .max_decoding_message_size(MAX_DECODING_MESSAGE_SIZE)
    }

    pub async fn call(&self, name: &str, json: &str) -> Result<String, Failure> {
        let method = self.method(name)?;
        let reply = self
            .call_message(&method, Self::request(&method, json)?)
            .await?;
        to_json(&reply)
    }

    pub async fn call_message(
        &self,
        method: &MethodDescriptor,
        request: DynamicMessage,
    ) -> Result<DynamicMessage, Failure> {
        let path = Self::path(method)?;
        let codec = DynamicCodec(method.output());
        let mut grpc = self.ready().await?;
        if method.is_server_streaming() {
            let mut stream = grpc
                .server_streaming(tonic::Request::new(request), path, codec)
                .await?
                .into_inner();
            let first = stream.message().await?;
            return first.ok_or_else(|| Failure::invalid(i18n::t("qt_stream")));
        }
        Ok(grpc
            .unary(tonic::Request::new(request), path, codec)
            .await?
            .into_inner())
    }

    pub async fn stream(
        &self,
        name: &str,
        json: &str,
    ) -> Result<impl Stream<Item = Result<DynamicMessage, Status>> + use<>, Failure> {
        let method = self.method(name)?;
        let request = Self::request(&method, json)?;
        let path = Self::path(&method)?;
        let mut grpc = self.ready().await?;
        Ok(grpc
            .server_streaming(
                tonic::Request::new(request),
                path,
                DynamicCodec(method.output()),
            )
            .await?
            .into_inner())
    }

    pub async fn watch_spectrum(
        &self,
        bands: u32,
        fps: u32,
    ) -> Result<tonic::Streaming<proto::SpectrumFrame>, Failure> {
        let mut client = self.kopuz_client();
        Ok(client
            .watch_spectrum(proto::WatchSpectrumRequest { bands, fps })
            .await?
            .into_inner())
    }
}

pub fn to_json(message: &DynamicMessage) -> Result<String, Failure> {
    let options = SerializeOptions::new()
        .stringify_64_bit_integers(false)
        .skip_default_fields(false);
    let mut out = Vec::new();
    let mut serializer = serde_json::Serializer::new(&mut out);
    let malformed = |error: &dyn std::fmt::Display| {
        tracing::warn!(%error, "a reply did not serialize");
        Failure {
            code: tonic::Code::DataLoss as i32,
            message: i18n::t("settings_read_failed"),
        }
    };
    message
        .serialize_with_options(&mut serializer, &options)
        .map_err(|error| malformed(&error))?;
    String::from_utf8(out).map_err(|error| malformed(&error))
}

#[derive(Clone)]
struct DynamicCodec(MessageDescriptor);

impl Codec for DynamicCodec {
    type Encode = DynamicMessage;
    type Decode = DynamicMessage;
    type Encoder = DynamicEncoder;
    type Decoder = DynamicDecoder;

    fn encoder(&mut self) -> Self::Encoder {
        DynamicEncoder
    }

    fn decoder(&mut self) -> Self::Decoder {
        DynamicDecoder(self.0.clone())
    }
}

struct DynamicEncoder;

impl Encoder for DynamicEncoder {
    type Item = DynamicMessage;
    type Error = Status;

    fn encode(&mut self, item: Self::Item, dst: &mut EncodeBuf<'_>) -> Result<(), Self::Error> {
        prost::Message::encode(&item, dst).map_err(|error| Status::internal(error.to_string()))
    }
}

struct DynamicDecoder(MessageDescriptor);

impl Decoder for DynamicDecoder {
    type Item = DynamicMessage;
    type Error = Status;

    fn decode(&mut self, src: &mut DecodeBuf<'_>) -> Result<Option<Self::Item>, Self::Error> {
        DynamicMessage::decode(self.0.clone(), src)
            .map(Some)
            .map_err(|error| Status::internal(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service() -> ServiceDescriptor {
        DescriptorPool::decode(proto::FILE_DESCRIPTOR_SET)
            .unwrap()
            .get_service_by_name(SERVICE)
            .unwrap()
    }

    #[test]
    fn rejects_unknown_request_fields_including_nested_fields() {
        let method = service()
            .methods()
            .find(|m| m.name() == "GetTracks")
            .unwrap();
        for body in [r#"{"paeg":{}}"#, r#"{"page":{"lmit":5}}"#] {
            let failure = Link::request(&method, body).err().unwrap();
            assert_eq!(failure.code, tonic::Code::InvalidArgument as i32);
            assert!(failure.message.contains("GetTracks"));
        }
        assert!(Link::request(&method, r#"{"page":{"limit":5}}"#).is_ok());
    }

    #[cfg(unix)]
    mod live;
}
