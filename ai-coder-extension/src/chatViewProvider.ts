import * as vscode from "vscode";

const WEBVIEW_TITLE = "AI Coder";

let currentView: vscode.WebviewView | undefined;

export class ChatViewProvider implements vscode.WebviewViewProvider {
  public static readonly viewType = "aiCoder.chatView";

  constructor(private readonly context: vscode.ExtensionContext) {}

  resolveWebviewView(
    webviewView: vscode.WebviewView,
    _context: vscode.WebviewViewResolveContext,
    _token: vscode.CancellationToken
  ) {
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
          await vscode.commands.executeCommand(
            "aiCoder.handleUserMessage",
            message.text
          );
          break;
        case "applyLastAnswer":
          await vscode.commands.executeCommand("aiCoder.applyLastAnswer");
          break;
      }
    });
  }

  private getHtmlForWebview(webview: vscode.Webview): string {
    // For now, serve a minimal HTML shell. You can later swap this
    // to the React/Vite bundle from `webview-ui/dist`.
    const nonce = getNonce();

    const scriptUri = webview.asWebviewUri(
      vscode.Uri.joinPath(
        this.context.extensionUri,
        "media",
        "webview-bootstrap.js"
      )
    );

    const stylesUri = webview.asWebviewUri(
      vscode.Uri.joinPath(
        this.context.extensionUri,
        "media",
        "webview.css"
      )
    );

    return /* html */ `<!DOCTYPE html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta http-equiv="Content-Security-Policy"
      content="default-src 'none'; img-src ${
        webview.cspSource
      } https: data:; script-src 'nonce-${nonce}'; style-src ${
      webview.cspSource
    } 'unsafe-inline';" />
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

export function postToChatWebview(message: any) {
  if (!currentView) {
    return;
  }
  currentView.webview.postMessage(message);
}

function getNonce() {
  let text = "";
  const possible =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
  for (let i = 0; i < 32; i++) {
    text += possible.charAt(Math.floor(Math.random() * possible.length));
  }
  return text;
}

