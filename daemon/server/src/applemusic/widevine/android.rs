//! Widevine through the NDK: `AMediaDrm` for the licence, and an `AMediaCodec`
//! wired to an `AMediaCrypto` that decrypts and decodes each sample together.
//!
//! The C API rather than `android.media` over JNI, so nothing here needs a Java
//! class loader or a thread attached to the VM.

use std::ffi::{CStr, c_void};
use std::ptr::{NonNull, null, null_mut};
use std::time::{Duration, Instant};

use ndk_sys as sys;

use super::super::cenc::{AudioConfig, EncryptedSample};
use super::super::pcm::{AacDecoder, PcmFormat};
use super::WIDEVINE_SYSTEM_ID;
use super::mediadrm::{sample_crypto_info, widevine_uuid_halves};

const AAC_MIME: &CStr = c"audio/mp4a-latm";
const KEY_MIME: &CStr = c"audio/mp4";

/// `AudioFormat.ENCODING_PCM_16BIT`, what an AAC decoder emits unless asked for float.
const PCM_16BIT: i32 = 2;

/// How long one dequeue call blocks. Short, so a cancelled track is noticed quickly.
const DEQUEUE_TIMEOUT_US: i64 = 10_000;

/// How long the codec may refuse input or withhold output before it counts as hung.
const CODEC_STALL: Duration = Duration::from_secs(5);

fn check(status: sys::media_status_t, what: &str) -> Result<(), String> {
    if status == sys::media_status_t::AMEDIA_OK {
        Ok(())
    } else {
        Err(format!("{what} failed (media status {})", status.0))
    }
}

/// An open `MediaDrm` session holding one track's content keys.
pub struct DrmSession {
    drm: NonNull<sys::AMediaDrm>,
    session: sys::AMediaDrmSessionId,
}

/// A Widevine `MediaDrm` handle whose device certificate needs provisioning
/// before a session can be opened or a key request built.
pub struct ProvisioningRequest {
    drm: NonNull<sys::AMediaDrm>,
    /// Kept alive across the HTTP round-trip when provisioning through Java
    /// `MediaDrm`: Widevine binds the provisioning nonce to the instance that
    /// created the request.
    java_drm: Option<jni::objects::GlobalRef>,
    pub server_url: String,
    pub request: Vec<u8>,
}

/// Safety: same single-owner threading discipline as [`DrmSession`].
unsafe impl Send for ProvisioningRequest {}

impl ProvisioningRequest {
    /// Deliver the provisioning server's response and release the handle so a
    /// fresh [`DrmSession`] can be opened.
    pub fn complete(mut self, response: &[u8]) -> Result<(), String> {
        if let Some(java_drm) = self.java_drm.take() {
            return jni_provide_provision_response(java_drm, response);
        }
        let status = unsafe {
            sys::AMediaDrm_provideProvisionResponse(
                self.drm.as_ptr(),
                response.as_ptr(),
                response.len(),
            )
        };
        check(status, "provisioning MediaDrm")
    }
}

impl Drop for ProvisioningRequest {
    fn drop(&mut self) {
        if let Some(java_drm) = self.java_drm.take() {
            jni_close_media_drm(java_drm);
        }
        unsafe { sys::AMediaDrm_release(self.drm.as_ptr()) };
    }
}

/// Outcome of opening a Widevine session and building a licence challenge.
pub enum ChallengeOutcome {
    Ready { drm: DrmSession, challenge: Vec<u8> },
    NeedsProvisioning(ProvisioningRequest),
}

fn get_provision_request(
    drm: NonNull<sys::AMediaDrm>,
    force_l3: bool,
) -> Result<ProvisioningRequest, String> {
    let mut request = null();
    let mut request_len = 0usize;
    let mut url = null();
    let status = unsafe {
        sys::AMediaDrm_getProvisionRequest(drm.as_ptr(), &mut request, &mut request_len, &mut url)
    };
    if status == sys::media_status_t::AMEDIA_OK
        && !request.is_null()
        && request_len > 0
        && !url.is_null()
    {
        let server_url = unsafe { CStr::from_ptr(url) }
            .to_string_lossy()
            .into_owned();
        let request = unsafe { std::slice::from_raw_parts(request, request_len) }.to_vec();
        return Ok(ProvisioningRequest {
            drm,
            java_drm: None,
            server_url,
            request,
        });
    }

    // On Android 14+ with Widevine v18, NDK `AMediaDrm_getProvisionRequest`
    // passes an empty certType and fails with AMEDIA_ERROR_INVALID_PARAMETER
    // (-10004), whereas Java's `MediaDrm.getProvisionRequest()` passes "none".
    tracing::info!(
        status = status.0,
        force_l3,
        "am.mediadrm: NDK getProvisionRequest failed, falling back to Java MediaDrm"
    );
    match jni_get_provision_request(force_l3) {
        Ok((java_drm, server_url, request)) => Ok(ProvisioningRequest {
            drm,
            java_drm: Some(java_drm),
            server_url,
            request,
        }),
        Err(jni_err) => {
            unsafe { sys::AMediaDrm_release(drm.as_ptr()) };
            Err(format!(
                "building the MediaDrm provisioning request failed (NDK status {}; JNI: {jni_err})",
                status.0
            ))
        }
    }
}

fn jni_err(env: &mut jni::JNIEnv<'_>, what: &str, err: jni::errors::Error) -> String {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    format!("{what}: {err}")
}

fn jni_open_media_drm<'a>(
    env: &mut jni::JNIEnv<'a>,
    force_l3: bool,
) -> Result<jni::objects::JObject<'a>, String> {
    use jni::objects::JValue;

    let (msb, lsb) = widevine_uuid_halves();
    let uuid = env
        .new_object(
            "java/util/UUID",
            "(JJ)V",
            &[JValue::Long(msb), JValue::Long(lsb)],
        )
        .map_err(|e| jni_err(env, "new UUID", e))?;
    let media_drm = env
        .new_object(
            "android/media/MediaDrm",
            "(Ljava/util/UUID;)V",
            &[JValue::Object(&uuid)],
        )
        .map_err(|e| jni_err(env, "new MediaDrm", e))?;

    if force_l3 {
        let key = env
            .new_string("securityLevel")
            .map_err(|e| jni_err(env, "new_string", e))?;
        let val = env
            .new_string("L3")
            .map_err(|e| jni_err(env, "new_string", e))?;
        if let Err(e) = env.call_method(
            &media_drm,
            "setPropertyString",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &[JValue::Object(&key), JValue::Object(&val)],
        ) {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            tracing::debug!("am.mediadrm: Java setPropertyString(L3) refused: {e}");
        }
    }
    Ok(media_drm)
}

fn jni_get_provision_request(
    force_l3: bool,
) -> Result<(jni::objects::GlobalRef, String, Vec<u8>), String> {
    use jni::objects::{JByteArray, JString};

    let ctx = ndk_context::android_context();
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|e| format!("JavaVM::from_raw: {e}"))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| format!("attach_current_thread: {e}"))?;

    let media_drm = jni_open_media_drm(&mut env, force_l3)?;
    let result = (|| {
        let req = env
            .call_method(
                &media_drm,
                "getProvisionRequest",
                "()Landroid/media/MediaDrm$ProvisionRequest;",
                &[],
            )
            .and_then(|v| v.l())
            .map_err(|e| jni_err(&mut env, "MediaDrm.getProvisionRequest", e))?;
        let data_obj = env
            .call_method(&req, "getData", "()[B", &[])
            .and_then(|v| v.l())
            .map_err(|e| jni_err(&mut env, "ProvisionRequest.getData", e))?;
        let data = env
            .convert_byte_array(JByteArray::from(data_obj))
            .map_err(|e| jni_err(&mut env, "convert_byte_array", e))?;
        let url_obj = env
            .call_method(&req, "getDefaultUrl", "()Ljava/lang/String;", &[])
            .and_then(|v| v.l())
            .map_err(|e| jni_err(&mut env, "ProvisionRequest.getDefaultUrl", e))?;
        let url: String = env
            .get_string(&JString::from(url_obj))
            .map_err(|e| jni_err(&mut env, "get_string", e))?
            .into();
        if data.is_empty() || url.is_empty() {
            return Err("Java MediaDrm returned an empty provisioning request".to_string());
        }
        let global = env
            .new_global_ref(&media_drm)
            .map_err(|e| jni_err(&mut env, "new_global_ref", e))?;
        Ok((global, url, data))
    })();
    if result.is_err() {
        let _ = env.call_method(&media_drm, "close", "()V", &[]);
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
    }
    result
}

fn jni_provide_provision_response(
    java_drm: jni::objects::GlobalRef,
    response: &[u8],
) -> Result<(), String> {
    use jni::objects::JValue;

    let ctx = ndk_context::android_context();
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|e| format!("JavaVM::from_raw: {e}"))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| format!("attach_current_thread: {e}"))?;

    let result = (|| {
        let bytes = env
            .byte_array_from_slice(response)
            .map_err(|e| jni_err(&mut env, "byte_array_from_slice", e))?;
        env.call_method(
            java_drm.as_obj(),
            "provideProvisionResponse",
            "([B)V",
            &[JValue::Object(&bytes)],
        )
        .map_err(|e| jni_err(&mut env, "MediaDrm.provideProvisionResponse", e))?;
        Ok(())
    })();
    let _ = env.call_method(java_drm.as_obj(), "close", "()V", &[]);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    result
}

fn jni_close_media_drm(java_drm: jni::objects::GlobalRef) {
    let ctx = ndk_context::android_context();
    let Ok(vm) = (unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }) else {
        return;
    };
    let Ok(mut env) = vm.attach_current_thread() else {
        return;
    };
    let _ = env.call_method(java_drm.as_obj(), "close", "()V", &[]);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
}

/// Safety: `AMediaDrm` is a binder proxy whose calls are internally serialised,
/// and this type is only ever used by one thread at a time: it is created on a
/// blocking task, used across an await on the licence request, then moved into
/// the decode thread for good.
unsafe impl Send for DrmSession {}

impl DrmSession {
    /// Open a Widevine session and build a licence challenge for `pssh_box`.
    ///
    /// Tries L3 software security first so ordinary software AAC decoders can
    /// always use the keys; if the device has no L3 certificate and refuses to
    /// provision one (common on L1-provisioned devices), falls back to the
    /// device's default security level.
    pub fn open_and_challenge(pssh_box: &[u8]) -> Result<ChallengeOutcome, String> {
        match Self::open_and_challenge_with_level(pssh_box, true) {
            Ok(outcome) => Ok(outcome),
            Err(l3_err) => {
                tracing::warn!(
                    error = %l3_err,
                    "am.mediadrm: L3 session failed, retrying with device default security level"
                );
                Self::open_and_challenge_with_level(pssh_box, false)
            }
        }
    }

    pub fn open_and_challenge_with_level(
        pssh_box: &[u8],
        force_l3: bool,
    ) -> Result<ChallengeOutcome, String> {
        let drm = unsafe { sys::AMediaDrm_createByUUID(WIDEVINE_SYSTEM_ID.as_ptr()) };
        let drm = NonNull::new(drm).ok_or("this device has no Widevine DRM")?;

        if force_l3 {
            let level = unsafe {
                sys::AMediaDrm_setPropertyString(
                    drm.as_ptr(),
                    c"securityLevel".as_ptr(),
                    c"L3".as_ptr(),
                )
            };
            if level != sys::media_status_t::AMEDIA_OK {
                tracing::warn!(
                    status = level.0,
                    "am.mediadrm: could not ask for L3, keeping the device default"
                );
            }
        }

        let mut session = sys::AMediaDrmSessionId {
            ptr: null(),
            length: 0,
        };
        let opened = unsafe { sys::AMediaDrm_openSession(drm.as_ptr(), &mut session) };
        if opened == sys::media_status_t::AMEDIA_DRM_NOT_PROVISIONED {
            tracing::info!(
                force_l3,
                "am.mediadrm: openSession returned NOT_PROVISIONED"
            );
            return Ok(ChallengeOutcome::NeedsProvisioning(get_provision_request(
                drm, force_l3,
            )?));
        }
        if let Err(e) = check(opened, "opening a MediaDrm session") {
            unsafe { sys::AMediaDrm_release(drm.as_ptr()) };
            return Err(e);
        }

        let this = Self { drm, session };
        tracing::info!(
            level = this.property(c"securityLevel").as_deref().unwrap_or("?"),
            version = this.property(c"version").as_deref().unwrap_or("?"),
            "am.mediadrm: session open"
        );

        let mut request = null();
        let mut request_len = 0usize;
        let status = unsafe {
            sys::AMediaDrm_getKeyRequest(
                this.drm.as_ptr(),
                &this.session,
                pssh_box.as_ptr(),
                pssh_box.len(),
                KEY_MIME.as_ptr(),
                sys::AMediaDrmKeyType::KEY_TYPE_STREAMING,
                null(),
                0,
                &mut request,
                &mut request_len,
            )
        };
        if status == sys::media_status_t::AMEDIA_DRM_NOT_PROVISIONED {
            tracing::info!(
                force_l3,
                "am.mediadrm: getKeyRequest returned NOT_PROVISIONED"
            );
            let drm = this.into_unclosed_drm();
            return Ok(ChallengeOutcome::NeedsProvisioning(get_provision_request(
                drm, force_l3,
            )?));
        }
        check(status, "building the licence challenge")?;
        if request.is_null() || request_len == 0 {
            return Err("MediaDrm returned an empty licence challenge".to_string());
        }
        let challenge = unsafe { std::slice::from_raw_parts(request, request_len) }.to_vec();
        Ok(ChallengeOutcome::Ready {
            drm: this,
            challenge,
        })
    }

    fn into_unclosed_drm(self) -> NonNull<sys::AMediaDrm> {
        let drm = self.drm;
        unsafe {
            let _ = sys::AMediaDrm_closeSession(drm.as_ptr(), &self.session);
        }
        std::mem::forget(self);
        drm
    }

    fn property(&self, name: &CStr) -> Option<String> {
        let mut value = null();
        let status = unsafe {
            sys::AMediaDrm_getPropertyString(self.drm.as_ptr(), name.as_ptr(), &mut value)
        };
        if status != sys::media_status_t::AMEDIA_OK || value.is_null() {
            return None;
        }
        Some(
            unsafe { CStr::from_ptr(value) }
                .to_string_lossy()
                .into_owned(),
        )
    }

    /// Load Apple's licence into the session.
    pub fn provide_key_response(&self, licence: &[u8]) -> Result<(), String> {
        let mut key_set = sys::AMediaDrmKeySetId {
            ptr: null(),
            length: 0,
        };
        let status = unsafe {
            sys::AMediaDrm_provideKeyResponse(
                self.drm.as_ptr(),
                &self.session,
                licence.as_ptr(),
                licence.len(),
                &mut key_set,
            )
        };
        check(status, "loading the licence")
    }

    fn crypto(&self) -> Result<NonNull<sys::AMediaCrypto>, String> {
        let mut uuid = WIDEVINE_SYSTEM_ID;
        let crypto = unsafe {
            sys::AMediaCrypto_new(
                uuid.as_mut_ptr(),
                self.session.ptr.cast::<c_void>(),
                self.session.length,
            )
        };
        NonNull::new(crypto)
            .ok_or_else(|| "creating MediaCrypto for the session failed".to_string())
    }
}

impl Drop for DrmSession {
    fn drop(&mut self) {
        unsafe {
            let closed = sys::AMediaDrm_closeSession(self.drm.as_ptr(), &self.session);
            if closed != sys::media_status_t::AMEDIA_OK {
                tracing::debug!(status = closed.0, "am.mediadrm: closing the session failed");
            }
            sys::AMediaDrm_release(self.drm.as_ptr());
        }
    }
}

/// An AAC decoder that takes Widevine-encrypted samples.
pub struct MediaCodecAac {
    codec: NonNull<sys::AMediaCodec>,
    crypto: NonNull<sys::AMediaCrypto>,
    key_id: [u8; 16],
    input: AudioConfig,
    format: Option<PcmFormat>,
    output_ended: bool,
    /// Declared last so it is released after the codec and crypto that use its
    /// session, which [`Drop`] tears down first.
    _drm: DrmSession,
}

/// Safety: `AMediaCodec` may be driven from any thread as long as calls are not
/// concurrent, and this type is owned by the single decode thread.
unsafe impl Send for MediaCodecAac {}

impl MediaCodecAac {
    pub fn new(drm: DrmSession, key_id: &[u8], input: &AudioConfig) -> Result<Self, String> {
        let key_id: [u8; 16] = key_id
            .try_into()
            .map_err(|_| format!("a Widevine key id is 16 bytes, not {}", key_id.len()))?;

        let crypto = drm.crypto()?;
        if unsafe { sys::AMediaCrypto_requiresSecureDecoderComponent(AAC_MIME.as_ptr()) } {
            tracing::warn!(
                "am.mediacodec: the DRM asks for a secure AAC decoder; trying the plain one"
            );
        }

        let Some(codec) =
            NonNull::new(unsafe { sys::AMediaCodec_createDecoderByType(AAC_MIME.as_ptr()) })
        else {
            unsafe { sys::AMediaCrypto_delete(crypto.as_ptr()) };
            return Err("this device has no AAC decoder".to_string());
        };

        let this = Self {
            codec,
            crypto,
            key_id,
            input: input.clone(),
            format: None,
            output_ended: false,
            _drm: drm,
        };
        this.configure()?;
        Ok(this)
    }

    fn configure(&self) -> Result<(), String> {
        unsafe {
            let format = sys::AMediaFormat_new();
            if format.is_null() {
                return Err("allocating a MediaFormat failed".to_string());
            }
            sys::AMediaFormat_setString(format, c"mime".as_ptr(), AAC_MIME.as_ptr());
            sys::AMediaFormat_setInt32(
                format,
                c"sample-rate".as_ptr(),
                self.input.sample_rate as i32,
            );
            sys::AMediaFormat_setInt32(
                format,
                c"channel-count".as_ptr(),
                i32::from(self.input.channels),
            );
            sys::AMediaFormat_setInt32(format, c"is-adts".as_ptr(), 0);
            sys::AMediaFormat_setBuffer(
                format,
                c"csd-0".as_ptr(),
                self.input.codec_specific.as_ptr().cast::<c_void>(),
                self.input.codec_specific.len(),
            );

            let configured = sys::AMediaCodec_configure(
                self.codec.as_ptr(),
                format,
                null_mut(),
                self.crypto.as_ptr(),
                0,
            );
            sys::AMediaFormat_delete(format);
            check(configured, "configuring the AAC decoder")?;
            check(
                sys::AMediaCodec_start(self.codec.as_ptr()),
                "starting the AAC decoder",
            )
        }
    }

    /// Wait for a free input buffer, draining output meanwhile so the codec
    /// can't deadlock on a full output queue.
    fn input_slot(&mut self, out: &mut Vec<u8>) -> Result<usize, String> {
        let deadline = Instant::now() + CODEC_STALL;
        loop {
            let index = unsafe {
                sys::AMediaCodec_dequeueInputBuffer(self.codec.as_ptr(), DEQUEUE_TIMEOUT_US)
            };
            if index >= 0 {
                return Ok(index as usize);
            }
            self.drain(out, 0)?;
            if Instant::now() >= deadline {
                return Err("the AAC decoder stopped accepting input".to_string());
            }
        }
    }

    /// Collect every output buffer that is ready, waiting up to `timeout_us` for
    /// the first.
    fn drain(&mut self, out: &mut Vec<u8>, mut timeout_us: i64) -> Result<(), String> {
        loop {
            let mut info = sys::AMediaCodecBufferInfo {
                offset: 0,
                size: 0,
                presentationTimeUs: 0,
                flags: 0,
            };
            let index = unsafe {
                sys::AMediaCodec_dequeueOutputBuffer(self.codec.as_ptr(), &mut info, timeout_us)
            };
            timeout_us = 0;

            if index >= 0 {
                self.take_output(index as usize, &info, out)?;
                if info.flags & sys::AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM != 0 {
                    self.output_ended = true;
                    return Ok(());
                }
                continue;
            }
            match index as i32 {
                sys::AMEDIACODEC_INFO_TRY_AGAIN_LATER => return Ok(()),
                sys::AMEDIACODEC_INFO_OUTPUT_FORMAT_CHANGED => self.read_output_format()?,
                sys::AMEDIACODEC_INFO_OUTPUT_BUFFERS_CHANGED => {}
                other => return Err(format!("the AAC decoder failed (dequeue status {other})")),
            }
        }
    }

    fn take_output(
        &mut self,
        index: usize,
        info: &sys::AMediaCodecBufferInfo,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        if self.format.is_none() {
            self.format = Some(PcmFormat {
                sample_rate: self.input.sample_rate,
                channels: self.input.channels,
            });
        }
        let mut capacity = 0usize;
        let buffer =
            unsafe { sys::AMediaCodec_getOutputBuffer(self.codec.as_ptr(), index, &mut capacity) };
        let (offset, size) = (info.offset.max(0) as usize, info.size.max(0) as usize);
        let copy_result = if size == 0 {
            Ok(())
        } else if buffer.is_null() {
            Err(format!(
                "the AAC decoder returned a null output buffer for {size} bytes"
            ))
        } else if offset.checked_add(size).is_none_or(|end| end > capacity) {
            Err(format!(
                "the AAC decoder output slice ({offset}..+{size}) exceeds its {capacity}-byte buffer"
            ))
        } else {
            out.extend_from_slice(unsafe { std::slice::from_raw_parts(buffer.add(offset), size) });
            Ok(())
        };
        let released = check(
            unsafe { sys::AMediaCodec_releaseOutputBuffer(self.codec.as_ptr(), index, false) },
            "releasing a decoded buffer",
        );
        copy_result.and(released)
    }

    fn read_output_format(&mut self) -> Result<(), String> {
        unsafe {
            let format = sys::AMediaCodec_getOutputFormat(self.codec.as_ptr());
            if format.is_null() {
                return Ok(());
            }
            let mut rate = 0i32;
            let mut channels = 0i32;
            let mut encoding = PCM_16BIT;
            let has_rate = sys::AMediaFormat_getInt32(format, c"sample-rate".as_ptr(), &mut rate);
            let has_channels =
                sys::AMediaFormat_getInt32(format, c"channel-count".as_ptr(), &mut channels);
            sys::AMediaFormat_getInt32(format, c"pcm-encoding".as_ptr(), &mut encoding);
            sys::AMediaFormat_delete(format);

            if encoding != PCM_16BIT {
                return Err(format!(
                    "the AAC decoder emits PCM encoding {encoding}, not 16-bit"
                ));
            }
            if has_rate && has_channels && rate > 0 && channels > 0 {
                let format = PcmFormat {
                    sample_rate: rate as u32,
                    channels: channels as u16,
                };
                if self.format.is_some_and(|known| known != format) {
                    return Err(format!(
                        "the decoder changed its output to {format:?} mid-track"
                    ));
                }
                tracing::debug!(?format, "am.mediacodec: output format");
                self.format = Some(format);
            }
        }
        Ok(())
    }
}

impl AacDecoder for MediaCodecAac {
    fn decode(
        &mut self,
        sample: &EncryptedSample,
        data: &[u8],
        pts_us: u64,
    ) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let slot = self.input_slot(&mut out)?;

        let mut capacity = 0usize;
        let buffer =
            unsafe { sys::AMediaCodec_getInputBuffer(self.codec.as_ptr(), slot, &mut capacity) };
        if buffer.is_null() || data.len() > capacity {
            return Err(format!(
                "a {}-byte sample doesn't fit the decoder's {capacity}-byte buffer",
                data.len()
            ));
        }
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), buffer, data.len()) };

        let crypto = sample_crypto_info(sample);
        let mut clear: Vec<usize> = crypto.clear_bytes.iter().map(|&n| n as usize).collect();
        let mut encrypted: Vec<usize> =
            crypto.encrypted_bytes.iter().map(|&n| n as usize).collect();
        let mut key = self.key_id;
        let mut iv = crypto.iv;
        let info = unsafe {
            sys::AMediaCodecCryptoInfo_new(
                crypto.subsample_count(),
                key.as_mut_ptr(),
                iv.as_mut_ptr(),
                sys::cryptoinfo_mode_t::AMEDIACODECRYPTOINFO_MODE_AES_CTR,
                clear.as_mut_ptr(),
                encrypted.as_mut_ptr(),
            )
        };
        if info.is_null() {
            return Err("allocating the sample's CryptoInfo failed".to_string());
        }
        let queued = unsafe {
            sys::AMediaCodec_queueSecureInputBuffer(self.codec.as_ptr(), slot, 0, info, pts_us, 0)
        };
        unsafe { sys::AMediaCodecCryptoInfo_delete(info) };
        check(queued, "decrypting a sample")?;

        self.drain(&mut out, 0)?;
        Ok(out)
    }

    fn finish(&mut self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let slot = self.input_slot(&mut out)?;
        check(
            unsafe {
                sys::AMediaCodec_queueInputBuffer(
                    self.codec.as_ptr(),
                    slot,
                    0,
                    0,
                    0,
                    sys::AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM,
                )
            },
            "ending the stream",
        )?;

        let deadline = Instant::now() + CODEC_STALL;
        while !self.output_ended {
            self.drain(&mut out, DEQUEUE_TIMEOUT_US)?;
            if Instant::now() >= deadline {
                return Err("the AAC decoder never signalled the end of stream".to_string());
            }
        }
        Ok(out)
    }

    fn flush(&mut self) -> Result<(), String> {
        check(
            unsafe { sys::AMediaCodec_flush(self.codec.as_ptr()) },
            "flushing the AAC decoder",
        )?;
        self.output_ended = false;
        Ok(())
    }

    fn format(&self) -> Option<PcmFormat> {
        self.format
    }
}

impl Drop for MediaCodecAac {
    fn drop(&mut self) {
        unsafe {
            sys::AMediaCodec_stop(self.codec.as_ptr());
            sys::AMediaCodec_delete(self.codec.as_ptr());
            sys::AMediaCrypto_delete(self.crypto.as_ptr());
        }
    }
}
