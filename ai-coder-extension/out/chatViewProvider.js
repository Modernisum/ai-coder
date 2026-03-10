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
Object.defineProperty(exports, "__esModule", { value: true });
exports.ChatViewProvider = void 0;
exports.postToChatWebview = postToChatWebview;
const vscode = __importStar(require("vscode"));
const WEBVIEW_TITLE = "AI Coder";
let currentView;
class ChatViewProvider {
    constructor(context) {
        this.context = context;
    }
    resolveWebviewView(webviewView, _context, _token) {
        const webview = webviewView.webview;
        webview.options = {
            enableScripts: true,
        };
        currentView = webviewView;
        webview.html = this.getHtmlForWebview(webview);
        webviewView.title = WEBVIEW_TITLE;
        webview.onDidReceiveMessage(async (message) => {
            switch (message.type) {
                case "userMessage":
                    // Extension side will forward this to backend via command from extension.ts
                    await vscode.commands.executeCommand("aiCoder.handleUserMessage", message.text);
                    break;
                case "applyLastAnswer":
                    await vscode.commands.executeCommand("aiCoder.applyLastAnswer");
                    break;
            }
        });
    }
    getHtmlForWebview(webview) {
        // For now, serve a minimal HTML shell. You can later swap this
        // to the React/Vite bundle from `webview-ui/dist`.
        const nonce = getNonce();
        const scriptUri = webview.asWebviewUri(vscode.Uri.joinPath(this.context.extensionUri, "media", "webview-bootstrap.js"));
        const stylesUri = webview.asWebviewUri(vscode.Uri.joinPath(this.context.extensionUri, "media", "webview.css"));
        return /* html */ `<!DOCTYPE html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta http-equiv="Content-Security-Policy"
      content="default-src 'none'; img-src ${webview.cspSource} https: data:; script-src 'nonce-${nonce}'; style-src ${webview.cspSource} 'unsafe-inline';" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <link href="${stylesUri}" rel="stylesheet" />
    <title>${WEBVIEW_TITLE}</title>
  </head>
  <body>
    <div id="root" class="ai-coder-root">
      <div class="ai-coder-header">AI Coder</div>
      <div id="messages" class="ai-coder-messages"></div>
      <form id="chat-form" class="ai-coder-input-row">
        <textarea id="chat-input" rows="2" placeholder="Ask AI Coder anything about your code..."></textarea>
        <button type="submit">Send</button>
      </form>
      <button id="apply-last-answer" class="ai-coder-apply-btn" type="button">
        Apply last AI answer to editor
      </button>
    </div>
    <script nonce="${nonce}" src="${scriptUri}"></script>
  </body>
</html>`;
    }
}
exports.ChatViewProvider = ChatViewProvider;
ChatViewProvider.viewType = "aiCoder.chatView";
function postToChatWebview(message) {
    if (!currentView) {
        return;
    }
    currentView.webview.postMessage(message);
}
function getNonce() {
    let text = "";
    const possible = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    for (let i = 0; i < 32; i++) {
        text += possible.charAt(Math.floor(Math.random() * possible.length));
    }
    return text;
}
//# sourceMappingURL=chatViewProvider.js.map