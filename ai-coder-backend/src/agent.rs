use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;
use std::process::Command;
use tokio::fs;
use tracing::info;

// ─── JSON Tool Schemas for DeepSeek ──────────────────────────────────────────
pub fn get_agent_tools() -> serde_json::Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Read the complete contents of a file to understand its context.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "file_path": {
                            "type": "string",
                            "description": "The absolute or relative path to the file to read."
                        }
                    },
                    "required": ["file_path"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "edit_file",
                "description": "Replace a specific line range in a file with new code.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "file_path": {
                            "type": "string",
                            "description": "Path to the file being edited."
                        },
                        "start_line": {
                            "type": "integer",
                            "description": "1-indexed starting line number to replace."
                        },
                        "end_line": {
                            "type": "integer",
                            "description": "1-indexed ending line number to replace (inclusive)."
                        },
                        "new_code": {
                            "type": "string",
                            "description": "The new raw code content to insert."
                        }
                    },
                    "required": ["file_path", "start_line", "end_line", "new_code"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "run_terminal_command",
                "description": "Execute a shell command (e.g. 'cargo check', 'npm test') to verify code.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": {
                            "type": "string",
                            "description": "The command string to execute."
                        }
                    },
                    "required": ["command"]
                }
            }
        }
    ])
}

// ─── Tool Implementations ───────────────────────────────────────────────────

pub async fn tool_read_file(file_path: &str) -> Result<String> {
    info!("Agent called tool: read_file({})", file_path);
    let path = Path::new(file_path);
    if !path.exists() {
        return Ok(format!("Error: File not found at {}", file_path));
    }
    
    let content = fs::read_to_string(path).await.context("Failed to read file")?;
    // Add line numbers helper for the AI
    let numbered = content
        .lines()
        .enumerate()
        .map(|(i, line)| format!("{:4} | {}", i + 1, line))
        .collect::<Vec<_>>()
        .join("\n");
        
    Ok(format!("File Content (with line numbers):\n{}", numbered))
}

pub async fn tool_edit_file(
    file_path: &str,
    start_line: usize,
    end_line: usize,
    new_code: &str,
) -> Result<String> {
    info!("Agent called tool: edit_file({}, lines {}-{})", file_path, start_line, end_line);
    let path = Path::new(file_path);
    if !path.exists() {
        return Ok(format!("Error: File not found at {}", file_path));
    }

    let content = fs::read_to_string(path).await?;
    let mut lines: Vec<&str> = content.lines().collect();

    if start_line == 0 || start_line > lines.len() || start_line > end_line {
        return Ok("Error: Invalid line numbers provided.".to_string());
    }

    // Convert to 0-indexed range for Rust Vec manipulation
    let start_idx = start_line - 1;
    let end_idx = std::cmp::min(end_line, lines.len()); // non-inclusive end

    let new_lines: Vec<&str> = new_code.lines().collect();
    
    // Replace the specified range
    lines.splice(start_idx..end_idx, new_lines);

    let final_content = lines.join("\n") + "\n";
    fs::write(path, final_content).await?;

    Ok(format!("Successfully replaced lines {}-{} in {}", start_line, end_line, file_path))
}

pub async fn tool_run_terminal(command: &str) -> Result<String> {
    info!("Agent called tool: run_terminal_command({})", command);
    
    // Use 'cmd /c' on Windows, 'sh -c' on Unix
    #[cfg(target_os = "windows")]
    let out = Command::new("cmd").args(["/C", command]).output();
    
    #[cfg(not(target_os = "windows"))]
    let out = Command::new("sh").args(["-c", command]).output();

    match out {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let mut result = String::new();
            if !stdout.is_empty() {
                result.push_str(&format!("STDOUT:\n{}\n", stdout));
            }
            if !stderr.is_empty() {
                result.push_str(&format!("STDERR:\n{}\n", stderr));
            }
            if result.is_empty() {
                result.push_str("Command executed successfully with no output.");
            }
            Ok(result)
        }
        Err(e) => Ok(format!("Failed to execute command: {}", e)),
    }
}
