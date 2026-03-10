use std::path::Path;
use tree_sitter::{Parser, Query, QueryCursor};

#[derive(Debug, Clone)]
pub struct CodeChunk {
    pub content: String,
    pub start_line: usize,
    pub end_line: usize,
    pub node_type: String,
}

pub fn get_language_and_query(path: &Path) -> Option<(tree_sitter::Language, &'static str)> {
    let ext = path.extension()?.to_str()?;
    
    match ext {
        "rs" => Some((
            tree_sitter_rust::LANGUAGE.into(),
            r#"
            (function_item) @chunk
            (impl_item) @chunk
            (struct_item) @chunk
            "#,
        )),
        "ts" | "tsx" => Some((
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            r#"
            (function_declaration) @chunk
            (class_declaration) @chunk
            (method_definition) @chunk
            (arrow_function) @chunk
            "#,
        )),
        "py" => Some((
            tree_sitter_python::LANGUAGE.into(),
            r#"
            (function_definition) @chunk
            (class_definition) @chunk
            "#,
        )),
        _ => None,
    }
}

pub fn extract_chunks(path: &Path, source_code: &str) -> Vec<CodeChunk> {
    let Some((language, query_str)) = get_language_and_query(path) else {
        return vec![CodeChunk {
            content: format!("File: {}\n---\n{}", path.to_string_lossy(), source_code),
            start_line: 1,
            end_line: source_code.lines().count().max(1),
            node_type: "fallback_whole_file".to_string(),
        }];
    };

    let mut parser = Parser::new();
    if parser.set_language(&language).is_err() {
        return Vec::new();
    }

    let Some(tree) = parser.parse(source_code, None) else {
        return Vec::new();
    };
    
    let root_node = tree.root_node();
    let Ok(query) = Query::new(&language, query_str) else {
        return Vec::new();
    };
    
    let mut cursor = QueryCursor::new();
    let matches = cursor.matches(&query, root_node, source_code.as_bytes());
    
    let mut chunks = Vec::new();
    let file_path_str = path.to_string_lossy().to_string();

    for m in matches {
        for capture in m.captures {
            let node = capture.node;
            
            let start_line = node.start_position().row + 1; // 1-indexed
            let end_line = node.end_position().row + 1;
            
            if let Ok(node_text) = node.utf8_text(source_code.as_bytes()) {
                // Contextual Metadata Addition
                let enhanced_content = format!(
                    "File: {} | Lines: {}-{}\n{}",
                    file_path_str, start_line, end_line, node_text
                );

                chunks.push(CodeChunk {
                    content: enhanced_content,
                    start_line,
                    end_line,
                    node_type: node.kind().to_string(),
                });
            }
        }
    }

    chunks
}
