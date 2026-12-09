//! Pollinations Classic — text-to-image gratis tanpa key.
//!
//! Satu model (`sana`), maks 768x768, watermark di pojok, dan limit
//! 1 gambar/45 detik per IP. NSFW tidak difilter selama `safe` tidak diisi.
//!
//! `ponytail:` hanya text-to-image. Edit gambar butuh `gen.pollinations.ai`
//! yang mewajibkan key.

use oktz_plugin_api::{HttpCall, HttpError, HttpGet, HttpResponse};
use serde_json::Value;

use crate::common::encode_uri_component;

const BASE: &str = "https://image.pollinations.ai/prompt";
const TIMEOUT_MS: u64 = 120_000;

fn pesan_error(res: &HttpResponse) -> String {
    let body = res.text();
    let pesan = serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|v| {
            v.pointer("/error/message")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .filter(|s| !s.is_empty())
        .unwrap_or(body);
    let retry = res
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("retry-after"))
        .map(|(_, v)| format!(" (retry-after {v} detik)"))
        .unwrap_or_default();
    format!("pollinations {}: {pesan}{retry}", res.status)
}

/// Gambar dari prompt. `width`/`height` dipotong ke 768 oleh server.
pub fn gambar(
    http: &dyn HttpGet,
    prompt: &str,
    width: u32,
    height: u32,
    seed: u64,
) -> Result<Vec<u8>, HttpError> {
    let url = format!(
        "{BASE}/{}?width={width}&height={height}&seed={seed}",
        encode_uri_component(prompt)
    );
    let res = http.call(&HttpCall::get(url).with_timeout(TIMEOUT_MS))?;
    if res.status >= 400 {
        return Err(HttpError {
            message: pesan_error(&res),
        });
    }
    let data = res.body.bytes().to_vec();
    if data.is_empty() {
        return Err(HttpError {
            message: "pollinations: hasil kosong".to_string(),
        });
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use oktz_plugin_api::{HttpBody, HttpResponse};
    use std::sync::{Arc, Mutex};

    #[derive(Debug)]
    struct Stub {
        seen: Mutex<Vec<String>>,
        status: u16,
        body: &'static str,
        headers: Vec<(String, String)>,
    }

    impl Stub {
        fn baru(status: u16, body: &'static str) -> Arc<Stub> {
            Arc::new(Stub {
                seen: Mutex::new(Vec::new()),
                status,
                body,
                headers: Vec::new(),
            })
        }
    }

    impl HttpGet for Stub {
        fn call(&self, req: &HttpCall) -> Result<HttpResponse, HttpError> {
            self.seen.lock().unwrap().push(req.url.clone());
            Ok(HttpResponse {
                status: self.status,
                body: HttpBody::Bytes {
                    data: Arc::from(self.body.as_bytes().to_vec()),
                    mimetype: None,
                },
                headers: self.headers.clone(),
            })
        }
        fn get(&self, url: &str) -> Result<HttpResponse, HttpError> {
            self.call(&HttpCall::get(url))
        }
        fn post_json(&self, _: &str, _: &Value) -> Result<HttpResponse, HttpError> {
            unreachable!()
        }
        fn post_form(&self, _: &str, _: &str) -> Result<HttpResponse, HttpError> {
            unreachable!()
        }
        fn post_multipart(
            &self,
            _: &str,
            _: &[(&str, HttpBody)],
        ) -> Result<HttpResponse, HttpError> {
            unreachable!()
        }
    }

    #[test]
    fn membawa_prompt_terenkode_dan_ukuran() {
        let http = Stub::baru(200, "JPEG");
        let data = gambar(http.as_ref(), "kucing oranye", 768, 768, 42).unwrap();
        assert_eq!(data, b"JPEG");
        let url = http.seen.lock().unwrap()[0].clone();
        assert!(url.contains("kucing%20oranye"), "{url}");
        assert!(url.contains("width=768"));
        assert!(url.contains("height=768"));
        assert!(url.contains("seed=42"));
    }

    #[test]
    fn status_402_jadi_error_dengan_pesan_host() {
        let http = Stub::baru(
            402,
            r#"{"status":402,"error":{"message":"Free limit reached: 1 image every 45 seconds per IP. Retry after 44s"}}"#,
        );
        let e = gambar(http.as_ref(), "kucing", 768, 768, 1).unwrap_err();
        assert!(e.message.contains("Free limit reached"));
    }
}
