(() => {
  const vscode = acquireVsCodeApi();

  const messagesEl = document.getElementById("messages");
  const formEl = document.getElementById("chat-form");
  const inputEl = document.getElementById("chat-input");
  const applyBtn = document.getElementById("apply-last-answer");

  function appendMessage(sender, text) {
    const row = document.createElement("div");
    row.className = `msg msg-${sender}`;
    row.textContent = text;
    messagesEl.appendChild(row);
    messagesEl.scrollTop = messagesEl.scrollHeight;
  }

  window.addEventListener("message", (event) => {
    const message = event.data;
    switch (message.type) {
      case "assistantMessage":
        appendMessage("assistant", message.text);
        break;
      case "status":
        appendMessage("status", message.text);
        break;
    }
  });

  formEl.addEventListener("submit", (e) => {
    e.preventDefault();
    const text = inputEl.value.trim();
    if (!text) return;
    appendMessage("user", text);
    vscode.postMessage({ type: "userMessage", text });
    inputEl.value = "";
  });

  if (applyBtn) {
    applyBtn.addEventListener("click", () => {
      vscode.postMessage({ type: "applyLastAnswer" });
    });
  }
})();

