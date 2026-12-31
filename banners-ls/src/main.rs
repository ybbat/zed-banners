use std::collections::HashMap;

use lsp_server::{ErrorCode, Message, Response, ResponseError};
use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, CompletionItem, CompletionItemKind,
    CompletionList, CompletionOptions, CompletionParams, CompletionResponse, CompletionTextEdit,
    DidChangeConfigurationParams, DidChangeTextDocumentParams, DidOpenTextDocumentParams,
    DocumentFormattingParams, InitializeParams, InsertTextFormat, Position, Range,
    ServerCapabilities, TextDocumentSyncKind, TextEdit, WorkspaceEdit,
    notification::{
        DidChangeConfiguration, DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument,
        Notification,
    },
    request::{CodeActionRequest, Completion, Formatting, Request},
};

mod banner;
mod languages;

use banner::{Banner, Comment, pad_lines};
use languages::markers;

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Config {
    width: Option<usize>,
    fill_chars: Option<Vec<char>>,
    tab_sizes: HashMap<String, usize>,
}

impl Config {
    fn width(&self) -> usize {
        self.width.unwrap_or(80)
    }
    fn fill_chars(&self) -> &[char] {
        self.fill_chars.as_deref().unwrap_or(&['-', '='])
    }
    fn tab_width(&self, language_id: &str) -> usize {
        self.tab_sizes.get(language_id).copied().unwrap_or(4)
    }
}

struct Document {
    language_id: String,
    text: String,
}

struct Server {
    docs: HashMap<lsp_types::Uri, Document>,
    config: Config,
}

impl Server {
    fn handle_request(
        &mut self,
        req: lsp_server::Request,
    ) -> Result<serde_json::Value, ResponseError> {
        let result = match req.method.as_str() {
            CodeActionRequest::METHOD => {
                serde_json::to_value(code_actions(&self.docs, &self.config, &parse(req.params)?))
            }
            Completion::METHOD => {
                let params: CompletionParams = parse(req.params)?;
                let pos = params.text_document_position.position;
                let items = self
                    .docs
                    .get(&params.text_document_position.text_document.uri)
                    .and_then(|doc| {
                        let line = doc.text.lines().nth(pos.line as usize)?;
                        Some(completion_items(
                            line,
                            pos.line,
                            &self.config,
                            &doc.language_id,
                        ))
                    })
                    .unwrap_or_default();
                serde_json::to_value(CompletionResponse::List(CompletionList {
                    is_incomplete: true,
                    items,
                }))
            }
            Formatting::METHOD => {
                let params: DocumentFormattingParams = parse(req.params)?;
                let changes = match self.docs.get(&params.text_document.uri) {
                    Some(doc) => {
                        // update tab size in case it changed since server started
                        self.config
                            .tab_sizes
                            .insert(doc.language_id.clone(), params.options.tab_size as usize);
                        pad_doc(doc, &self.config, 0..usize::MAX)
                    }
                    None => Vec::new(),
                };
                serde_json::to_value(changes)
            }
            method => {
                return Err(error(
                    ErrorCode::MethodNotFound,
                    format!("unsupported: {method}"),
                ));
            }
        };
        result.map_err(|e| error(ErrorCode::InternalError, e.to_string()))
    }

    fn handle_notification(
        &mut self,
        notification: lsp_server::Notification,
    ) -> Result<(), String> {
        match notification.method.as_str() {
            DidOpenTextDocument::METHOD => {
                let p: DidOpenTextDocumentParams =
                    parse(notification.params).map_err(|e| e.message)?;
                let document = Document {
                    language_id: p.text_document.language_id,
                    text: p.text_document.text,
                };
                self.docs.insert(p.text_document.uri, document);
            }
            DidChangeTextDocument::METHOD => {
                let mut p: DidChangeTextDocumentParams =
                    parse(notification.params).map_err(|e| e.message)?;
                let Some(doc) = self.docs.get_mut(&p.text_document.uri) else {
                    return Err(format!(
                        "changed a document that isn't open: {:?}",
                        p.text_document.uri
                    ));
                };
                if let Some(change) = p.content_changes.pop() {
                    doc.text = change.text;
                };
            }
            DidCloseTextDocument::METHOD => {
                let p: lsp_types::DidCloseTextDocumentParams =
                    parse(notification.params).map_err(|e| e.message)?;
                self.docs.remove(&p.text_document.uri);
            }
            DidChangeConfiguration::METHOD => {
                let p: DidChangeConfigurationParams =
                    parse(notification.params).map_err(|e| e.message)?;
                self.config =
                    serde_json::from_value(p.settings).map_err(|e| format!("bad settings: {e}"))?
            }
            _ => {}
        };
        Ok(())
    }
}

fn parse<P: serde::de::DeserializeOwned>(params: serde_json::Value) -> Result<P, ResponseError> {
    serde_json::from_value(params).map_err(|e| error(ErrorCode::InvalidParams, e.to_string()))
}

fn error(code: ErrorCode, message: impl Into<String>) -> ResponseError {
    ResponseError {
        code: code as i32,
        message: message.into(),
        data: None,
    }
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (connection, io_threads) = lsp_server::Connection::stdio();

    let (id, params) = connection.initialize_start()?;

    let init_params: InitializeParams = serde_json::from_value(params)?;
    let config: Config = init_params
        .initialization_options
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();

    let server_capabilities = ServerCapabilities {
        text_document_sync: Some(lsp_types::TextDocumentSyncCapability::Kind(
            TextDocumentSyncKind::FULL, // TODO: incremental logic if files are expected to be very large
        )),
        code_action_provider: Some(lsp_types::CodeActionProviderCapability::Simple(true)),
        completion_provider: Some(CompletionOptions::default()),
        document_formatting_provider: Some(lsp_types::OneOf::Left(true)),
        ..Default::default()
    };

    let initialize_data = serde_json::json!({
      "capabilities": server_capabilities,
      "serverInfo": {
        "name": "banners-ls",
        "version": "0.1"
      }
    });

    connection.initialize_finish(id, initialize_data)?;

    let mut server = Server {
        docs: HashMap::new(),
        config,
    };
    for msg in &connection.receiver {
        match msg {
            Message::Request(req) => {
                if connection.handle_shutdown(&req)? {
                    break;
                }
                let id = req.id.clone();
                let response = match server.handle_request(req) {
                    Ok(result) => Response::new_ok(id, result),
                    Err(e) => Response::new_err(id, e.code, e.message),
                };
                connection.sender.send(response.into())?;
            }
            Message::Notification(n) => {
                if let Err(e) = server.handle_notification(n) {
                    eprintln!("banners-ls: {e}");
                };
            }
            Message::Response(_) => {}
        }
    }

    drop(connection);
    io_threads.join()?;
    Ok(())
}

fn code_actions(
    docs: &HashMap<lsp_types::Uri, Document>,
    config: &Config,
    params: &lsp_types::CodeActionParams,
) -> Vec<CodeActionOrCommand> {
    let Some(doc) = docs.get(&params.text_document.uri) else {
        return vec![];
    };
    let lines = params.range.start.line as usize..params.range.end.line as usize + 1;
    let edits = pad_doc(doc, config, lines);
    if edits.is_empty() {
        return vec![];
    }
    let edit = WorkspaceEdit {
        changes: Some(HashMap::from([(params.text_document.uri.clone(), edits)])),
        ..Default::default()
    };
    vec![CodeActionOrCommand::CodeAction(CodeAction {
        title: "Pad banner".into(),
        kind: Some(CodeActionKind::REFACTOR_REWRITE),
        edit: Some(edit),
        ..Default::default()
    })]
}

fn line_range(n: usize, line: &str) -> Range {
    let n = n as u32;
    Range::new(
        Position::new(n, 0),
        Position::new(n, line.encode_utf16().count() as u32),
    )
}

fn pad_doc(doc: &Document, config: &Config, lines: std::ops::Range<usize>) -> Vec<TextEdit> {
    let language = &doc.language_id;
    pad_lines(
        &doc.text,
        lines,
        config.width(),
        config.tab_width(language),
        config.fill_chars(),
        markers(language),
    )
    .map(|(n, line, padded)| TextEdit::new(line_range(n, line), padded))
    .collect()
}

fn completion_items(
    line: &str,
    line_no: u32,
    config: &Config,
    language_id: &str,
) -> Vec<CompletionItem> {
    let markers = markers(language_id);

    let (comment, text) = match Comment::parse(line, markers) {
        Some(parsed) => parsed,
        None => {
            // empty line where "banner" is being typed should offer completion
            let body = line.trim_start_matches([' ', '\t']);
            match markers.first() {
                Some(&marker) if body.len() >= 2 && "banner".starts_with(body) => (
                    Comment {
                        indent: &line[..line.len() - body.len()],
                        marker,
                    },
                    body,
                ),
                _ => return Vec::new(),
            }
        }
    };

    let (before, typed) = text.rsplit_once(' ').unwrap_or(("", text));

    // only offer completion if typing "banner", regular fuzzy matching is a bit too loose for this usecase
    if typed.len() < 2 || !"banner".starts_with(typed) {
        return Vec::new();
    }

    let (existing, title) = match Banner::from_comment(comment, before, config.fill_chars()) {
        Some(banner) => (Some(banner.fill_char), banner.title),
        None => (None, Some(before.trim()).filter(|t| !t.is_empty())),
    };

    // first choice is an existing fill_char on this line, then the rest of them
    let choices = existing.into_iter().chain(
        config
            .fill_chars()
            .iter()
            .copied()
            .filter(|&c| Some(c) != existing),
    );

    choices
        .enumerate()
        .filter_map(|(i, fill_char)| {
            let banner = Banner {
                comment,
                space: " ",
                fill_char,
                title: Some(title.unwrap_or("title")),
            };

            let fill = banner.fill(config.width(), config.tab_width(language_id))?;

            // if we haven't written a title then we want a snippet to place cursor
            let (new_text, format) = match title {
                Some(_) => (banner.before_fill() + &fill, InsertTextFormat::PLAIN_TEXT),
                None => (
                    format!(
                        "{}${{1:title}} {}$0",
                        snippet_escape(&banner.before_title()),
                        snippet_escape(&fill)
                    ),
                    InsertTextFormat::SNIPPET,
                ),
            };

            Some(CompletionItem {
                label: format!("banner {fill_char}"),
                kind: Some(CompletionItemKind::TEXT),
                detail: Some(format!("{}{fill}", banner.before_fill().trim_start())),
                insert_text_format: Some(format),
                text_edit: Some(CompletionTextEdit::Edit(TextEdit::new(
                    line_range(line_no as usize, line), // replace the whole line
                    new_text,
                ))),
                sort_text: Some(format!("~{i}")), // ~ to prioritise other LSP completions
                ..Default::default()
            })
        })
        .collect()
}

// \ } $ are special characters in snippet strings
fn snippet_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('}', "\\}")
        .replace('$', "\\$")
}
