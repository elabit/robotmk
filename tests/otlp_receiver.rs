use anyhow::Result as AnyhowResult;
use axum::{Router, body::Bytes, extract::State, http::StatusCode, routing::post};
use opentelemetry_proto::tonic::collector::logs::v1::ExportLogsServiceRequest;
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::{AnyValue, KeyValue, any_value::Value};
use opentelemetry_proto::tonic::resource::v1::Resource;
use prost::Message;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;

#[derive(Default)]
struct ReceivedExports {
    traces: Vec<ExportTraceServiceRequest>,
    logs: Vec<ExportLogsServiceRequest>,
}

/// Receives OTLP/HTTP exports with protobuf payload on a free port of the loopback interface.
pub struct FakeOtlpReceiver {
    port: u16,
    received: Arc<Mutex<ReceivedExports>>,
}

impl FakeOtlpReceiver {
    pub async fn start() -> AnyhowResult<Self> {
        let received = Arc::<Mutex<ReceivedExports>>::default();
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let router = Router::new()
            .route("/v1/traces", post(receive_traces))
            .route("/v1/logs", post(receive_logs))
            .with_state(received.clone());
        tokio::spawn(async move { axum::serve(listener, router).await });
        Ok(Self { port, received })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Names of the received spans with the given value of the attribute `rf.type`.
    pub fn span_names(&self, rf_type: &str) -> Vec<String> {
        self.received
            .lock()
            .unwrap()
            .traces
            .iter()
            .flat_map(|request| &request.resource_spans)
            .flat_map(|resource_spans| &resource_spans.scope_spans)
            .flat_map(|scope_spans| &scope_spans.spans)
            .filter(|span| string_attribute(&span.attributes, "rf.type") == Some(rf_type))
            .map(|span| span.name.clone())
            .collect()
    }

    /// Distinct sets of resource attributes with the given key prefix among the received traces.
    pub fn trace_resource_attributes(&self, key_prefix: &str) -> Vec<Vec<(String, String)>> {
        distinct(
            self.received
                .lock()
                .unwrap()
                .traces
                .iter()
                .flat_map(|request| &request.resource_spans)
                .map(|resource_spans| {
                    resource_attributes(resource_spans.resource.as_ref(), key_prefix)
                }),
        )
    }

    /// Distinct sets of resource attributes with the given key prefix among the received logs.
    pub fn log_resource_attributes(&self, key_prefix: &str) -> Vec<Vec<(String, String)>> {
        distinct(
            self.received
                .lock()
                .unwrap()
                .logs
                .iter()
                .flat_map(|request| &request.resource_logs)
                .map(|resource_logs| {
                    resource_attributes(resource_logs.resource.as_ref(), key_prefix)
                }),
        )
    }

    pub fn log_bodies(&self) -> Vec<String> {
        self.received
            .lock()
            .unwrap()
            .logs
            .iter()
            .flat_map(|request| &request.resource_logs)
            .flat_map(|resource_logs| &resource_logs.scope_logs)
            .flat_map(|scope_logs| &scope_logs.log_records)
            .filter_map(|log_record| string_value(log_record.body.as_ref()))
            .map(str::to_string)
            .collect()
    }
}

async fn receive_traces(
    State(received): State<Arc<Mutex<ReceivedExports>>>,
    body: Bytes,
) -> StatusCode {
    match ExportTraceServiceRequest::decode(body) {
        Ok(request) => {
            received.lock().unwrap().traces.push(request);
            StatusCode::OK
        }
        Err(error) => {
            eprintln!("Failed to decode the exported traces: {error}");
            StatusCode::BAD_REQUEST
        }
    }
}

async fn receive_logs(
    State(received): State<Arc<Mutex<ReceivedExports>>>,
    body: Bytes,
) -> StatusCode {
    match ExportLogsServiceRequest::decode(body) {
        Ok(request) => {
            received.lock().unwrap().logs.push(request);
            StatusCode::OK
        }
        Err(error) => {
            eprintln!("Failed to decode the exported logs: {error}");
            StatusCode::BAD_REQUEST
        }
    }
}

fn string_value(value: Option<&AnyValue>) -> Option<&str> {
    match value?.value.as_ref()? {
        Value::StringValue(string) => Some(string),
        _ => None,
    }
}

fn string_attribute<'a>(attributes: &'a [KeyValue], key: &str) -> Option<&'a str> {
    attributes
        .iter()
        .find(|attribute| attribute.key == key)
        .and_then(|attribute| string_value(attribute.value.as_ref()))
}

fn resource_attributes(resource: Option<&Resource>, key_prefix: &str) -> Vec<(String, String)> {
    let mut attributes: Vec<_> = resource
        .unwrap()
        .attributes
        .iter()
        .filter(|attribute| attribute.key.starts_with(key_prefix))
        .map(|attribute| {
            (
                attribute.key.clone(),
                string_value(attribute.value.as_ref()).unwrap().to_string(),
            )
        })
        .collect();
    attributes.sort();
    attributes
}

fn distinct<T: Ord>(items: impl Iterator<Item = T>) -> Vec<T> {
    let mut items: Vec<_> = items.collect();
    items.sort();
    items.dedup();
    items
}
