//! A request body read from an app file, and a reply written to one (LLP 1108 D6 R2).
use super::{Request, MAX_BODY_FROM_PATH};
use exact_js_value::json::Json as WebJson;
use serde_json::{json, Value as Json};

const INVALID_PATH: &str = "exactBodyFrom must be an app:/ path";
const INVALID_RANGE: &str =
    "exactBodyFrom needs safe integer byte positions with 0 <= start <= end";

/// The file bytes to send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileRange {
    /// Offset of the first byte, counting from zero.
    pub start: u64,
    /// Offset just past the last byte. Leave unset to read through EOF.
    pub end: Option<u64>,
}

/// An HTTP body the host opens under the request's file grant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyFrom {
    /// The app file (`app:/…`) to open under `fs.read`.
    pub path: String,
    /// The part to send. `None` sends the whole file.
    pub range: Option<FileRange>,
}

// The web host has its own JSON reader to keep serde out of its wasm.
macro_rules! file_reader {
    ($value:ident, $json:ident) => {{
        let (path, range) = match $json {
            $value::Null => return Ok(None),
            $value::String(path) => (path.as_str(), None),
            _ => (
                $json["path"].as_str().ok_or(INVALID_PATH)?,
                Some(FileRange {
                    start: $json["start"].as_u64().ok_or(INVALID_RANGE)?,
                    end: $json
                        .get("end")
                        .map(|v| v.as_u64().ok_or(INVALID_RANGE))
                        .transpose()?,
                }),
            ),
        };
        Ok(Some(Box::new(Self {
            path: path.into(),
            range,
        })))
    }};
}

impl BodyFrom {
    /// An older host rejects an object in place of a path. A separate range
    /// field would let that host send the whole file.
    pub fn json(&self) -> Json {
        let Some(range) = self.range else {
            return self.path.clone().into();
        };
        let mut part = json!({ "path": self.path, "start": range.start });
        if let Some(end) = range.end {
            part["end"] = end.into();
        }
        part
    }

    /// Decode the file option before checking the request with [`Request::body_from_refusal`].
    pub fn from_json(value: &Json) -> Result<Option<Box<Self>>, &'static str> {
        file_reader!(Json, value)
    }

    /// Decode the same option in the web host.
    pub fn from_web_json(value: &WebJson) -> Result<Option<Box<Self>>, &'static str> {
        file_reader!(WebJson, value)
    }
}

impl Request {
    /// Read the whole file at `path` as the request body.
    pub fn body_from(self, path: impl Into<String>) -> Self {
        self.file_body(path, None)
    }

    /// Read from `start` up to the exclusive `end` (or EOF). The host
    /// refuses a range past EOF before sending the request.
    pub fn body_from_range(self, path: impl Into<String>, start: u64, end: Option<u64>) -> Self {
        self.file_body(path, Some(FileRange { start, end }))
    }

    fn file_body(mut self, path: impl Into<String>, range: Option<FileRange>) -> Self {
        self.body_from = Some(Box::new(BodyFrom {
            path: path.into(),
            range,
        }));
        self
    }

    /// The host still checks the grant and the range against the file it opens.
    pub fn body_from_refusal(&self) -> Option<&'static str> {
        let BodyFrom { path, range } = self.body_from.as_deref()?;
        if range.is_some_and(|r| {
            let end = r.end.unwrap_or(r.start);
            end >= 1 << 53 || r.start > end
        }) {
            Some(INVALID_RANGE)
        } else if !path.starts_with("app:/") {
            Some(INVALID_PATH)
        } else if path.len() > MAX_BODY_FROM_PATH {
            Some("exactBodyFrom: a path is at most 4096 bytes")
        } else if !self.body.is_empty() {
            Some("fetch: a request has one body: body or exactBodyFrom")
        } else if self.stream
            && ["ws:", "wss:"].iter().any(|scheme| {
                self.url
                    .get(..scheme.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(scheme))
            })
        {
            Some("exactBodyFrom: a WebSocket sends no body")
        } else if ["GET", "HEAD"]
            .iter()
            .any(|m| self.method.eq_ignore_ascii_case(m))
        {
            Some("fetch: a GET or HEAD request cannot have a body")
        } else if self.storage.is_some()
            || self.continuation.is_some()
            || self.surface.is_some()
            || self.is_native()
            || self.is_auth()
            || self.is_share_ack()
        {
            Some("only HTTP takes exactBodyFrom")
        } else {
            None
        }
    }

    /// With a 2xx reply's body written to the app file `path` (see
    /// [`Request::body_to`]): `fetch(url, {exactBodyTo})`.
    pub fn body_to(mut self, path: impl Into<String>) -> Self {
        self.body_to = Some(path.into());
        self
    }

    /// Why this request's [`Request::body_to`] is refused, if it is: a path
    /// that is not a plain `app:/` one, a stream, a `HEAD` (its reply has no
    /// body to write), or work that is not HTTP. The path's grant and its
    /// parent directory are the host's to check.
    pub fn body_to_refusal(&self) -> Option<&'static str> {
        let path = self.body_to.as_deref()?;
        let segments = path.get(5..).unwrap_or("").split('/');
        if !path.starts_with("app:/") {
            Some("exactBodyTo must be an app:/ path")
        } else if path.len() > MAX_BODY_FROM_PATH {
            Some("exactBodyTo: a path is at most 4096 bytes")
        } else if path.contains('\0') || segments.into_iter().any(|s| s == "." || s == "..") {
            Some("exactBodyTo: an app:/ path has no . or .. segment")
        } else if self.stream {
            Some("exactBodyTo: a stream's body is its messages, not a file")
        } else if self.method.eq_ignore_ascii_case("HEAD") {
            Some("exactBodyTo: a HEAD reply has no body to write")
        } else if self.storage.is_some()
            || self.continuation.is_some()
            || self.surface.is_some()
            || self.is_native()
            || self.is_auth()
            || self.is_share_ack()
        {
            Some("only HTTP takes exactBodyTo")
        } else {
            None
        }
    }
}
