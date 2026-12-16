use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use serde_json::Value;

use crate::openai_policy::{open_ai_error_message, open_ai_parameters};

pub struct ResultText {
    pub text: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub first_token_ms: Option<u64>,
}

pub type DeltaHandler<'a> = &'a mut (dyn FnMut(&str, &str) + Send);

pub struct OpenAi {
    client: reqwest::Client,
    endpoint: String,
    key: String,
    pub model: String,
    pub deep_model: String,
}

impl OpenAi {
    pub fn new(key: String, model: String, deep_model: String) -> Result<Self, reqwest::Error> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()?;
        Ok(Self {
            client,
            endpoint: "https://api.openai.com/v1/responses".into(),
            key,
            model,
            deep_model,
        })
    }

    pub fn configured(&self) -> bool {
        !self.key.is_empty() && !self.model.is_empty()
    }

    pub async fn run(
        &self,
        prompt: &str,
        instructions: &str,
        deep: bool,
        on_delta: Option<DeltaHandler<'_>>,
        cancel: Option<&AtomicBool>,
    ) -> Result<ResultText, String> {
        if !self.configured() {
            return Err("OpenAI API requiere OPENAI_API_KEY en el servidor.".into());
        }
        if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            return Err("Análisis cancelado".into());
        }
        let operation = self.request(prompt, instructions, deep, on_delta);
        tokio::select! {
            biased;
            () = cancelled(cancel) => Err("Análisis cancelado".into()),
            result = operation => result.map_err(|status| {
                open_ai_error_message(status.map(f64::from)).expect("static OpenAI error")
            }),
        }
    }

    async fn request(
        &self,
        prompt: &str,
        instructions: &str,
        deep: bool,
        on_delta: Option<DeltaHandler<'_>>,
    ) -> Result<ResultText, Option<u16>> {
        let (setting, effort, timeout) = if deep {
            ("COPILOT_OPENAI_DEEP_EFFORT", "low", 120)
        } else {
            ("COPILOT_OPENAI_EFFORT", "none", 30)
        };
        let effort = std::env::var(setting).unwrap_or_else(|_| effort.into());
        let units = |text: &str| text.encode_utf16().collect();
        let mut params = open_ai_parameters(
            units(&self.model),
            units(&self.deep_model),
            units(prompt),
            units(instructions),
            units(&effort),
            deep,
        )
        .map_err(|_| None)?;
        let on_delta = on_delta.filter(|_| !deep);
        if on_delta.is_some() {
            params["stream"] = Value::Bool(true);
        }
        let start = Instant::now();
        let reply = self
            .client
            .post(&self.endpoint)
            .bearer_auth(&self.key)
            .timeout(Duration::from_secs(timeout))
            .json(&params)
            .send()
            .await
            .map_err(|_| None)?;
        if !reply.status().is_success() {
            return Err(Some(reply.status().as_u16()));
        }
        match on_delta {
            Some(handler) => stream(reply, start, handler).await.ok_or(None),
            None => {
                let response = reply.json::<Value>().await.map_err(|_| None)?;
                complete(response, String::new(), None).ok_or(None)
            }
        }
    }
}

async fn cancelled(cancel: Option<&AtomicBool>) {
    let Some(flag) = cancel else {
        return std::future::pending().await;
    };
    while !flag.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn complete(response: Value, streamed: String, first_token_ms: Option<u64>) -> Option<ResultText> {
    if response["status"] != "completed" {
        return None;
    }
    let direct = response["output_text"]
        .as_str()
        .filter(|text| !text.is_empty());
    let items = || {
        response["output"]
            .as_array()?
            .iter()
            .filter(|item| item["type"] == "message")
            .filter_map(|item| item["content"].as_array())
            .flatten()
            .filter(|part| part["type"] == "output_text")
            .filter_map(|part| part["text"].as_str())
            .collect::<String>()
            .into()
    };
    let text = direct
        .map(str::to_owned)
        .or_else(items)
        .filter(|text| !text.is_empty())
        .unwrap_or(streamed);
    let text =
        text.trim_matches(|ch: char| (ch.is_whitespace() && ch != '\u{85}') || ch == '\u{feff}');
    if text.is_empty() {
        return None;
    }
    Some(ResultText {
        text: text.into(),
        model: response["model"].as_str()?.into(),
        input_tokens: response["usage"]["input_tokens"].as_u64().unwrap_or(0),
        output_tokens: response["usage"]["output_tokens"].as_u64().unwrap_or(0),
        first_token_ms,
    })
}

#[derive(Default)]
struct Stream {
    line: Vec<u8>,
    data: Vec<u8>,
    saw_cr: bool,
    response: Option<Value>,
    text: String,
    first_token_ms: Option<u64>,
}

impl Stream {
    fn push(
        &mut self,
        mut bytes: &[u8],
        start: Instant,
        handler: &mut DeltaHandler<'_>,
    ) -> Option<()> {
        while !bytes.is_empty() {
            if self.saw_cr && bytes.first() == Some(&b'\n') {
                bytes = &bytes[1..];
            }
            self.saw_cr = false;
            let edge = bytes.iter().position(|byte| matches!(byte, b'\r' | b'\n'));
            let Some(edge) = edge else {
                self.line.extend_from_slice(bytes);
                break;
            };
            self.line.extend_from_slice(&bytes[..edge]);
            self.saw_cr = bytes[edge] == b'\r';
            bytes = &bytes[edge + 1..];
            if self.line.is_empty() {
                self.event(start, handler)?;
            } else if let Some(value) = self.line.strip_prefix(b"data:") {
                if !self.data.is_empty() {
                    self.data.push(b'\n');
                }
                self.data
                    .extend_from_slice(value.strip_prefix(b" ").unwrap_or(value));
            }
            self.line.clear();
        }
        Some(())
    }

    fn event(&mut self, start: Instant, handler: &mut DeltaHandler<'_>) -> Option<()> {
        let data = std::mem::take(&mut self.data);
        if data.is_empty() || data == b"[DONE]" {
            return Some(());
        }
        let mut value: Value = serde_json::from_slice(&data).ok()?;
        match value["type"].as_str() {
            Some("response.output_text.delta") => {
                let delta = value["delta"].as_str()?;
                self.first_token_ms
                    .get_or_insert_with(|| (start.elapsed().as_secs_f64() * 1000.0).round() as u64);
                self.text.push_str(delta);
                handler(delta, &self.text);
            }
            Some("response.completed") => self.response = Some(value["response"].take()),
            Some("response.incomplete" | "response.failed" | "error") => return None,
            _ => {}
        }
        Some(())
    }
}

async fn stream(
    mut reply: reqwest::Response,
    start: Instant,
    mut handler: DeltaHandler<'_>,
) -> Option<ResultText> {
    let mut stream = Stream::default();
    while let Some(chunk) = reply.chunk().await.ok()? {
        stream.push(&chunk, start, &mut handler)?;
    }
    complete(stream.response?, stream.text, stream.first_token_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, http::HeaderMap, routing::post};
    use serde_json::json;

    #[tokio::test]
    async fn responses_request_and_result_match_contract() -> Result<(), Box<dyn std::error::Error>>
    {
        let service = Router::new().route("/responses", post(
            |headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers["authorization"], "Bearer fixture");
                assert_eq!(body["model"], "gpt-6.1-terra");
                assert_eq!(body["input"], "Transcripción");
                assert_eq!(body["instructions"], "Analiza");
                assert_eq!(body["reasoning"]["effort"], "low");
                assert_eq!(body["store"], false);
                assert_eq!(body["max_output_tokens"], 6000);
                Json(json!({
                    "status":"completed",
                    "model":"gpt-6.1-terra",
                    "output":[{"type":"message","content":[{"type":"output_text","text":" Resultado. "}]}],
                    "usage":{"input_tokens":23,"output_tokens":6}
                }))
            }
        ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let mut client = OpenAi::new("fixture".into(), "gpt-5".into(), "gpt-6.1-terra".into())?;
        client.endpoint = format!("http://{}/responses", listener.local_addr()?);
        let task = tokio::spawn(async { axum::serve(listener, service).await });
        let result = client
            .run("Transcripción", "Analiza", true, None, None)
            .await;
        task.abort();
        let result = result?;
        assert_eq!(result.text, "Resultado.");
        assert_eq!(result.input_tokens, 23);
        assert_eq!(result.output_tokens, 6);
        assert_eq!(result.first_token_ms, None);
        Ok(())
    }

    #[test]
    fn streamed_delta_handles_split_crlf_and_finishes_with_usage() {
        let mut assembled = Vec::new();
        let mut handler = |_: &str, text: &str| assembled.push(text.to_owned());
        let mut handler: DeltaHandler<'_> = &mut handler;
        let mut stream = Stream::default();
        let input = concat!(
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hola, \"}\r\n\r\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"día\"}\n\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"model\":\"modelo\",\"usage\":{\"input_tokens\":7,\"output_tokens\":3}}}\n\n",
        );
        let start = Instant::now();
        for byte in input.as_bytes().chunks(1) {
            stream.push(byte, start, &mut handler).expect("valid event");
        }
        let answer =
            complete(stream.response.unwrap(), stream.text, stream.first_token_ms).unwrap();
        assert_eq!(assembled, ["Hola, ", "Hola, día"]);
        assert_eq!(answer.text, "Hola, día");
        assert_eq!(answer.input_tokens, 7);
        assert_eq!(answer.output_tokens, 3);
    }
}
