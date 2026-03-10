use std::path::Path;

use streaming_iterator::StreamingIterator;
use tree_sitter::{Language, Node, Parser, Query, QueryCursor};

#[derive(Debug, Clone)]
pub struct ParsedChunk {
    pub content: String,
    pub ast_node_type: Option<String>,
    pub start_line: usize,
    pub end_line: usize,
}

fn language_for_path(path: &str) -> Option<(Language, &'static str)> {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())?;

    match ext.as_str() {
        "rs" => Some((tree_sitter_rust::LANGUAGE.into(), "rust")),
        "py" => Some((tree_sitter_python::LANGUAGE.into(), "python")),
        "ts" | "js" => Some((tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(), "typescript")),
        "tsx" | "jsx" => Some((tree_sitter_typescript::LANGUAGE_TSX.into(), "tsx")),
        _ => None,
    }
}

fn query_for_lang(lang_name: &str) -> &'static str {
    match lang_name {
        "rust" => r#"
            (function_item) @chunk
            (impl_item) @chunk
            (struct_item) @chunk
            (enum_item) @chunk
            (trait_item) @chunk
            (mod_item) @chunk
        "#,
        "python" => r#"
            (function_definition) @chunk
            (class_definition) @chunk
        "#,
        "typescript" | "tsx" => r#"
            (function_declaration) @chunk
            (class_declaration) @chunk
            (interface_declaration) @chunk
            (type_alias_declaration) @chunk
            (enum_declaration) @chunk
            (method_definition) @chunk
        "#,
        _ => "",
    }
}

fn slice_source(source: &str, start_byte: usize, end_byte: usize) -> String {
    let bytes = source.as_bytes();
    let start = start_byte.min(bytes.len());
    let end = end_byte.min(bytes.len());
    String::from_utf8_lossy(&bytes[start..end]).to_string()
}

fn with_metadata(file_path: &str, start_line: usize, end_line: usize, code: &str) -> String {
    format!("File: {file_path} | Lines: {start_line}-{end_line}\n{code}")
}

fn node_lines(node: &Node) -> (usize, usize) {
    let start = node.start_position().row as usize + 1;
    let end = node.end_position().row as usize + 1;
    (start, end.max(start))
}

fn fallback_line_chunks(file_path: &str, source: &str) -> Vec<ParsedChunk> {
    let lines: Vec<&str> = source.lines().collect();
    if lines.is_empty() {
        return vec![];
    }

    let chunk_lines = 200usize;
    let overlap = 20usize;
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let end = (i + chunk_lines).min(lines.len());
        let start_line = i + 1;
        let end_line = end;
        let code = lines[i..end].join("\n");
        out.push(ParsedChunk {
            content: with_metadata(file_path, start_line, end_line, &code),
            ast_node_type: Some("fallback_lines".to_string()),
            start_line,
            end_line,
        });
        if end == lines.len() {
            break;
        }
        i = end.saturating_sub(overlap);
    }

    out
}

pub fn chunk_source(file_path: &str, source: &str) -> Vec<ParsedChunk> {
    let Some((language, lang_name)) = language_for_path(file_path) else {
        return fallback_line_chunks(file_path, source);
    };

    let mut parser = Parser::new();
    if parser.set_language(&language).is_err() {
        return fallback_line_chunks(file_path, source);
    }

    let Some(tree) = parser.parse(source, None) else {
        return fallback_line_chunks(file_path, source);
    };

    let query_src = query_for_lang(lang_name);
    let query = match Query::new(&language, query_src) {
        Ok(q) => q,
        Err(_) => return fallback_line_chunks(file_path, source),
    };

    let root = tree.root_node();
    let mut cursor = QueryCursor::new();
    let mut chunks = Vec::new();

    let mut matches = cursor.matches(&query, root, source.as_bytes());
    while let Some(m) = matches.next() {
        for cap in m.captures.iter() {
            let node = cap.node;
            let (start_line, end_line) = node_lines(&node);

            // Hard limits to keep embeddings cheap + stable.
            let span = node.end_byte().saturating_sub(node.start_byte());
            if span < 16 || span > 50_000 {
                continue;
            }

            let code = slice_source(source, node.start_byte(), node.end_byte());
            chunks.push(ParsedChunk {
                content: with_metadata(file_path, start_line, end_line, &code),
                ast_node_type: Some(node.kind().to_string()),
                start_line,
                end_line,
            });
        }
    }

    if chunks.is_empty() {
        return fallback_line_chunks(file_path, source);
    }

    chunks
}

