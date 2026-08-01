use nexus_mcp::bridge_request;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

const MAX_MESSAGE_BYTES: usize = 2 * 1024 * 1024;

fn main() {
    let profile_id = std::env::args()
        .skip_while(|argument| argument != "--profile")
        .nth(1)
        .or_else(|| std::env::var("NEXUS_MCP_PROFILE").ok())
        .unwrap_or_else(|| "default".to_owned());
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut stdout = io::stdout().lock();
    loop {
        let line = match read_bounded_line(&mut input) {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(error) => {
                let response = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": {"code": -32600, "message": error.to_string()}
                });
                let _ = writeln!(stdout, "{response}");
                let _ = stdout.flush();
                break;
            }
        };
        let message: Value = match serde_json::from_str(&line) {
            Ok(message) => message,
            Err(error) => {
                let response = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": {"code": -32700, "message": format!("Invalid JSON: {error}")}
                });
                let _ = writeln!(stdout, "{response}");
                let _ = stdout.flush();
                continue;
            }
        };
        let response = bridge_request(&profile_id, message).unwrap_or_else(|error| {
            eprintln!("Nexus MCP bridge: {error}");
            json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": {"code": -32000, "message": "NEXUS_APP_UNAVAILABLE"}
            })
        });
        // JSON-RPC notifications intentionally have no response on MCP stdout.
        if response.is_null() {
            continue;
        }
        let _ = writeln!(stdout, "{response}");
        let _ = stdout.flush();
    }
}

fn read_bounded_line(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if bytes.is_empty() {
                return Ok(None);
            }
            break;
        }
        let consumed = available
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(available.len(), |index| index + 1);
        if bytes.len().saturating_add(consumed) > MAX_MESSAGE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "MCP message exceeds Nexus limit",
            ));
        }
        bytes.extend_from_slice(&available[..consumed]);
        reader.consume(consumed);
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
            if bytes.last() == Some(&b'\r') {
                bytes.pop();
            }
            break;
        }
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn reads_one_protocol_line_without_the_terminator() {
        let mut input = Cursor::new(b"{\"jsonrpc\":\"2.0\"}\r\nnext\n".to_vec());
        assert_eq!(
            read_bounded_line(&mut input).expect("line"),
            Some("{\"jsonrpc\":\"2.0\"}".to_owned())
        );
        assert_eq!(
            read_bounded_line(&mut input).expect("line"),
            Some("next".to_owned())
        );
    }

    #[test]
    fn rejects_an_oversized_line_before_unbounded_allocation() {
        let mut input = Cursor::new(vec![b'x'; MAX_MESSAGE_BYTES + 1]);
        assert_eq!(
            read_bounded_line(&mut input)
                .expect_err("oversized input")
                .kind(),
            io::ErrorKind::InvalidData
        );
    }
}
