"use strict";
var __createBinding = (this && this.__createBinding) || (Object.create ? (function(o, m, k, k2) {
    if (k2 === undefined) k2 = k;
    var desc = Object.getOwnPropertyDescriptor(m, k);
    if (!desc || ("get" in desc ? !m.__esModule : desc.writable || desc.configurable)) {
      desc = { enumerable: true, get: function() { return m[k]; } };
    }
    Object.defineProperty(o, k2, desc);
}) : (function(o, m, k, k2) {
    if (k2 === undefined) k2 = k;
    o[k2] = m[k];
}));
var __setModuleDefault = (this && this.__setModuleDefault) || (Object.create ? (function(o, v) {
    Object.defineProperty(o, "default", { enumerable: true, value: v });
}) : function(o, v) {
    o["default"] = v;
});
var __importStar = (this && this.__importStar) || (function () {
    var ownKeys = function(o) {
        ownKeys = Object.getOwnPropertyNames || function (o) {
            var ar = [];
            for (var k in o) if (Object.prototype.hasOwnProperty.call(o, k)) ar[ar.length] = k;
            return ar;
        };
        return ownKeys(o);
    };
    return function (mod) {
        if (mod && mod.__esModule) return mod;
        var result = {};
        if (mod != null) for (var k = ownKeys(mod), i = 0; i < k.length; i++) if (k[i] !== "default") __createBinding(result, mod, k[i]);
        __setModuleDefault(result, mod);
        return result;
    };
})();
var __importDefault = (this && this.__importDefault) || function (mod) {
    return (mod && mod.__esModule) ? mod : { "default": mod };
};
Object.defineProperty(exports, "__esModule", { value: true });
exports.activate = activate;
exports.deactivate = deactivate;
const vscode = __importStar(require("vscode"));
const axios_1 = __importDefault(require("axios"));
const chatViewProvider_1 = require("./chatViewProvider");
const BACKEND_BASE_URL = "http://localhost:8081";
let active = {
    projectId: null,
    sessionId: generateId(),
};
let debouncedSyncState = null;
let lastAssistantAnswer = null;
let currentDiff = null;
const oldDecorationType = vscode.window.createTextEditorDecorationType({
    backgroundColor: "rgba(255, 0, 0, 0.08)",
    textDecoration: "line-through",
});
const newDecorationType = vscode.window.createTextEditorDecorationType({
    backgroundColor: "rgba(0, 255, 0, 0.08)",
});
function activate(context) {
    const provider = new chatViewProvider_1.ChatViewProvider(context);
    context.subscriptions.push(vscode.window.registerWebviewViewProvider(chatViewProvider_1.ChatViewProvider.viewType, provider));
    context.subscriptions.push(vscode.commands.registerCommand("aiCoder.openChat", () => {
        vscode.commands.executeCommand("workbench.view.explorer");
        vscode.commands.executeCommand("aiCoder.chatView.focus");
    }));
    context.subscriptions.push(vscode.commands.registerCommand("aiCoder.handleUserMessage", async (text) => {
        await handleUserMessage(text);
    }));
    context.subscriptions.push(vscode.commands.registerCommand("aiCoder.captureTerminalError", async () => {
        await captureTerminalError();
    }));
    context.subscriptions.push(vscode.commands.registerCommand("aiCoder.applyLastAnswer", async () => {
        await applyLastAnswerToEditor();
    }));
    context.subscriptions.push(vscode.commands.registerCommand("aiCoder.acceptAppliedChange", async () => {
        await acceptAppliedChange();
    }));
    context.subscriptions.push(vscode.commands.registerCommand("aiCoder.rejectAppliedChange", async () => {
        await rejectAppliedChange();
    }));
    context.subscriptions.push(vscode.languages.registerCodeLensProvider({ scheme: "file" }, new AICoderDiffCodeLensProvider()));
    // Workspace init → register project in Rust backend
    void initWorkspace();
    // Observer / Spy: editor & workspace events
    const syncStateNow = () => void sendActiveState();
    debouncedSyncState = debounce(syncStateNow, 500);
    context.subscriptions.push(vscode.window.onDidChangeActiveTextEditor(() => {
        debouncedSyncState?.();
    }));
    context.subscriptions.push(vscode.window.onDidChangeTextEditorSelection(() => {
        debouncedSyncState?.();
    }));
    context.subscriptions.push(vscode.workspace.onDidSaveTextDocument((doc) => {
        void syncSavedDocument(doc);
    }));
}
function deactivate() {
    // no-op
}
async function initWorkspace() {
    try {
        const folder = vscode.workspace.workspaceFolders?.[0];
        if (!folder) {
            return;
        }
        const name = folder.name;
        const root_path = folder.uri.fsPath;
        const res = await axios_1.default.post(`${BACKEND_BASE_URL}/api/init-workspace`, {
            name,
            root_path,
        });
        if (res.data?.project_id) {
            active.projectId = res.data.project_id;
        }
    }
    catch (err) {
        console.error("Failed to init workspace", err);
    }
}
async function sendActiveState() {
    if (!active.projectId)
        return;
    const editor = vscode.window.activeTextEditor;
    if (!editor)
        return;
    const fileUri = editor.document.uri;
    const workspaceFolder = vscode.workspace.getWorkspaceFolder(fileUri);
    const relPath = workspaceFolder
        ? vscode.workspace.asRelativePath(fileUri, false)
        : fileUri.fsPath;
    const selection = editor.selection;
    const cursorLine = selection.active.line + 1;
    const selectedText = editor.document.getText(selection) || null;
    try {
        await axios_1.default.post(`${BACKEND_BASE_URL}/api/sync-state`, {
            project_id: active.projectId,
            current_file: relPath,
            cursor_line: cursorLine,
            selected_text: selectedText,
        });
    }
    catch (err) {
        console.error("Failed to sync state", err);
    }
}
async function syncSavedDocument(doc) {
    if (!active.projectId)
        return;
    const fileUri = doc.uri;
    const workspaceFolder = vscode.workspace.getWorkspaceFolder(fileUri);
    const relPath = workspaceFolder
        ? vscode.workspace.asRelativePath(fileUri, false)
        : fileUri.fsPath;
    const content = doc.getText();
    try {
        await axios_1.default.post(`${BACKEND_BASE_URL}/api/sync-file`, {
            project_id: active.projectId,
            file_path: relPath.replace(/\\/g, "/"),
            content,
        });
    }
    catch (err) {
        console.error("Failed to sync file", err);
    }
}
async function handleUserMessage(text) {
    if (!active.projectId) {
        await initWorkspace();
        if (!active.projectId) {
            vscode.window.showErrorMessage("AI Coder backend not initialized. Is the Rust server running?");
            return;
        }
    }
    const editor = vscode.window.activeTextEditor;
    const current_file = editor && vscode.workspace.getWorkspaceFolder(editor.document.uri)
        ? vscode.workspace.asRelativePath(editor.document.uri, false)
        : editor?.document.uri.fsPath ?? null;
    const cursor_line = editor?.selection?.active?.line !== undefined
        ? editor.selection.active.line + 1
        : null;
    const selected_text = editor && !editor.selection.isEmpty
        ? editor.document.getText(editor.selection)
        : null;
    try {
        (0, chatViewProvider_1.postToChatWebview)({
            type: "assistantMessage",
            text: "...", // Initial loading state
        });
        const res = await axios_1.default.post(`${BACKEND_BASE_URL}/api/chat`, {
            project_id: active.projectId,
            user_id: "local-user",
            session_id: active.sessionId,
            message: text,
            current_file,
            cursor_line,
            selected_text,
        }, {
            responseType: "stream",
        });
        let fullAnswer = "";
        res.data.on("data", (chunk) => {
            const chunkStr = chunk.toString();
            // Server-Sent Events are formatted as `data: actual_text\n\n`
            const lines = chunkStr.split("\n");
            for (const line of lines) {
                if (line.startsWith("data:")) {
                    // Remove "data: " prefix (sometimes there is a space, sometimes not)
                    let content = line.slice(5).replace(/^ /, "");
                    if (content) {
                        // Axum SSE might encode newlines or we might just get straight characters.
                        // For safety:
                        fullAnswer += content.replace(/\\n/g, "\n");
                        (0, chatViewProvider_1.postToChatWebview)({
                            type: "assistantMessage",
                            text: fullAnswer,
                        });
                    }
                }
                else if (line.trim() !== "") {
                    // If Axum didn't strictly format it as `data:` and just flushed raw:
                    if (!line.startsWith("event:") && !line.startsWith("id:") && !line.startsWith("retry:")) {
                        // Optional fallback if SSE formatting is non-standard
                    }
                }
            }
        });
        res.data.on("end", () => {
            lastAssistantAnswer = fullAnswer;
        });
        res.data.on("error", (err) => {
            console.error("Stream error", err);
        });
    }
    catch (err) {
        console.error("Chat call failed", err);
        (0, chatViewProvider_1.postToChatWebview)({
            type: "assistantMessage",
            text: "Error contacting AI backend. See console for details.",
        });
    }
}
async function captureTerminalError() {
    const terminal = vscode.window.activeTerminal;
    if (!terminal) {
        vscode.window.showInformationMessage("No active terminal.");
        return;
    }
    await vscode.commands.executeCommand("workbench.action.terminal.selectAll");
    await vscode.commands.executeCommand("workbench.action.terminal.copySelection");
    const text = await vscode.env.clipboard.readText();
    if (!text.trim()) {
        vscode.window.showInformationMessage("No terminal output captured.");
        return;
    }
    const parsed = parseErrorLocation(text);
    const summary = parsed && parsed.file && parsed.line
        ? `Error in ${parsed.file}:${parsed.line}\n\n${text.slice(0, 2000)}`
        : text.slice(0, 2000);
    await handleUserMessage(summary);
}
function parseErrorLocation(output) {
    const lines = output.split(/\r?\n/);
    const regex = /([^\s:]+?\.(ts|tsx|js|jsx|rs|py|go|java|c|cpp|cc|h|hpp))[:(](\d+)[):]/;
    for (const line of lines) {
        const match = regex.exec(line);
        if (match) {
            const file = match[1];
            const lineNum = parseInt(match[3], 10);
            return { file, line: lineNum };
        }
    }
    return null;
}
function debounce(fn, delayMs) {
    let handle;
    return ((...args) => {
        if (handle)
            clearTimeout(handle);
        handle = setTimeout(() => fn(...args), delayMs);
    });
}
function generateId() {
    return Math.random().toString(36).slice(2) + Date.now().toString(36);
}
async function applyLastAnswerToEditor() {
    if (!lastAssistantAnswer) {
        vscode.window.showInformationMessage("No AI answer available to apply yet.");
        return;
    }
    const editor = vscode.window.activeTextEditor;
    if (!editor) {
        vscode.window.showInformationMessage("No active text editor.");
        return;
    }
    const selection = editor.selection;
    if (selection.isEmpty) {
        vscode.window.showInformationMessage("Select the code you want to replace, then click Apply.");
        return;
    }
    const document = editor.document;
    const oldRange = selection;
    const newText = lastAssistantAnswer;
    // Insert new text *below* old selection so diff is visible
    const insertPos = oldRange.end;
    const eol = document.eol === vscode.EndOfLine.CRLF ? "\r\n" : "\n";
    const wrappedNewText = `${eol}${newText}${eol}`;
    await editor.edit((editBuilder) => {
        editBuilder.insert(insertPos, wrappedNewText);
    });
    const lines = newText.split(/\r?\n/);
    const startLine = insertPos.line + 1;
    const endLine = startLine + lines.length - 1;
    const newStart = new vscode.Position(startLine, 0);
    const newEnd = new vscode.Position(endLine, lines[lines.length - 1]?.length ?? 0);
    const newRange = new vscode.Range(newStart, newEnd);
    currentDiff = {
        documentUri: document.uri.toString(),
        oldRange,
        newRange,
    };
    editor.setDecorations(oldDecorationType, [oldRange]);
    editor.setDecorations(newDecorationType, [newRange]);
    vscode.window.showInformationMessage("AI changes applied as diff. Use CodeLens above the new block to Accept or Reject.");
}
async function acceptAppliedChange() {
    if (!currentDiff) {
        return;
    }
    const editor = vscode.window.activeTextEditor;
    const snapshot = currentDiff;
    if (!editor || editor.document.uri.toString() !== snapshot.documentUri) {
        return;
    }
    await editor.edit((builder) => {
        builder.delete(snapshot.oldRange);
    });
    clearDiffDecorations(editor);
    currentDiff = null;
}
async function rejectAppliedChange() {
    if (!currentDiff) {
        return;
    }
    const editor = vscode.window.activeTextEditor;
    const snapshot = currentDiff;
    if (!editor || editor.document.uri.toString() !== snapshot.documentUri) {
        return;
    }
    await editor.edit((builder) => {
        builder.delete(snapshot.newRange);
    });
    clearDiffDecorations(editor);
    currentDiff = null;
}
function clearDiffDecorations(editor) {
    editor.setDecorations(oldDecorationType, []);
    editor.setDecorations(newDecorationType, []);
}
class AICoderDiffCodeLensProvider {
    provideCodeLenses(document, _token) {
        if (!currentDiff)
            return [];
        if (document.uri.toString() !== currentDiff.documentUri)
            return [];
        const position = currentDiff.newRange.start;
        const range = new vscode.Range(position, position);
        return [
            new vscode.CodeLens(range, {
                title: "Accept",
                command: "aiCoder.acceptAppliedChange",
            }),
            new vscode.CodeLens(range, {
                title: "Reject",
                command: "aiCoder.rejectAppliedChange",
            }),
        ];
    }
}
//# sourceMappingURL=extension.js.map